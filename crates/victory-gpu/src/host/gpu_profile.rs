//! Sampled GPU command intervals, collected at completed fences without
//! splitting submissions or adding waits. Readback is protected by the host's
//! submission mutex: a later execution cannot overwrite queries while read.
use super::*;
use std::fmt::Write as _;
use std::io::Write as _;
use std::sync::{
    Arc, Weak,
    atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed},
    mpsc,
};
use std::time::Duration;

const LIVE_LIMIT: usize = 64;
const FILE_LIMIT: usize = 64 << 20;
static LIVE: AtomicUsize = AtomicUsize::new(0);
static SERIAL: AtomicU64 = AtomicU64::new(0);
static REGISTRY: Mutex<Vec<Weak<Slot>>> = Mutex::new(Vec::new());
static DROPPED: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy)]
struct Config {
    every: u64,
    commands: usize,
    skip: usize,
}
fn number(value: Option<&str>, fallback: usize, min: usize, max: usize) -> usize {
    value
        .and_then(|v| v.parse().ok())
        .filter(|&n| (min..=max).contains(&n))
        .unwrap_or(fallback)
}
fn config() -> Config {
    static CONFIG: OnceLock<Config> = OnceLock::new();
    *CONFIG.get_or_init(|| Config {
        every: number(
            std::env::var("VICTORY_GPU_PROFILE_EVERY").ok().as_deref(),
            32,
            1,
            4096,
        ) as u64,
        commands: number(
            std::env::var("VICTORY_GPU_PROFILE_COMMANDS")
                .ok()
                .as_deref(),
            128,
            16,
            512,
        ),
        skip: number(
            std::env::var("VICTORY_GPU_PROFILE_SKIP").ok().as_deref(),
            0,
            0,
            8192,
        ),
    })
}
pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_GPU_PROFILE") && !super::timing())
}

struct Permit;
impl Permit {
    fn take() -> Option<Self> {
        LIVE.fetch_update(Relaxed, Relaxed, |n| (n < LIVE_LIMIT).then_some(n + 1))
            .ok()
            .map(|_| Self)
    }
}
impl Drop for Permit {
    fn drop(&mut self) {
        LIVE.fetch_sub(1, Relaxed);
    }
}
struct Queries {
    heap: ID3D12QueryHeap,
    back: ID3D12Resource,
    _permit: Permit,
}
impl Queries {
    fn new(device: &ID3D12Device, commands: usize) -> windows::core::Result<Self> {
        let permit = Permit::take().ok_or_else(windows::core::Error::empty)?;
        let mut heap = None;
        let mut back = None;
        // SAFETY: native object creation; the fixed bound includes an end stamp.
        unsafe {
            device.CreateQueryHeap(
                &D3D12_QUERY_HEAP_DESC {
                    Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP,
                    Count: commands as u32 + 1,
                    NodeMask: 0,
                },
                &mut heap,
            )?;
            device.CreateCommittedResource(
                &D3D12_HEAP_PROPERTIES {
                    Type: D3D12_HEAP_TYPE_READBACK,
                    ..Default::default()
                },
                D3D12_HEAP_FLAG_NONE,
                &D3D12_RESOURCE_DESC {
                    Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                    Width: (commands as u64 + 1) * 8,
                    Height: 1,
                    DepthOrArraySize: 1,
                    MipLevels: 1,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                    ..Default::default()
                },
                D3D12_RESOURCE_STATE_COPY_DEST,
                None,
                &mut back,
            )?;
        }
        Ok(Self {
            heap: heap.ok_or_else(windows::core::Error::empty)?,
            back: back.ok_or_else(windows::core::Error::empty)?,
            _permit: permit,
        })
    }
}
struct Recorder {
    serial: u64,
    config: Config,
    queries: Option<Queries>,
    labels: Vec<String>,
    seen: usize,
    ended: bool,
    closed: bool,
    allocation_failed: bool,
    queued: u64,
    reported: u64,
    fence: Option<u64>,
}
impl Recorder {
    fn new(serial: u64, config: Config) -> Self {
        Self {
            serial,
            config,
            queries: None,
            labels: Vec::new(),
            seen: 0,
            ended: false,
            closed: false,
            allocation_failed: false,
            queued: 0,
            reported: 0,
            fence: None,
        }
    }
    fn marker(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList,
        label: impl FnOnce() -> String,
    ) {
        if self.closed || self.allocation_failed {
            return;
        }
        let seen = self.seen;
        self.seen = self.seen.saturating_add(1);
        if seen < self.config.skip {
            return;
        }
        if self.labels.len() == self.config.commands {
            if !self.ended
                && let Some(q) = &self.queries
            {
                // SAFETY: recording the boundary before the first omitted command.
                unsafe {
                    list.EndQuery(
                        &q.heap,
                        D3D12_QUERY_TYPE_TIMESTAMP,
                        self.labels.len() as u32,
                    )
                };
                self.ended = true;
            }
            return;
        }
        if self.queries.is_none() {
            let Ok(q) = Queries::new(device, self.config.commands) else {
                self.allocation_failed = true;
                DROPPED.fetch_add(1, Relaxed);
                return;
            };
            self.queries = Some(q);
        }
        let q = self.queries.as_ref().expect("created above");
        // SAFETY: an open list and query slot below the fixed bound.
        unsafe {
            list.EndQuery(
                &q.heap,
                D3D12_QUERY_TYPE_TIMESTAMP,
                self.labels.len() as u32,
            )
        };
        self.labels.push(label().chars().take(300).collect());
    }
    fn close(&mut self, list: &ID3D12GraphicsCommandList) {
        if self.closed {
            return;
        }
        self.closed = true;
        let Some(q) = &self.queries else { return };
        if self.labels.is_empty() {
            return;
        }
        // SAFETY: queries owned by this recording and a sufficient COPY_DEST buffer.
        unsafe {
            if !self.ended {
                list.EndQuery(
                    &q.heap,
                    D3D12_QUERY_TYPE_TIMESTAMP,
                    self.labels.len() as u32,
                );
            }
            list.ResolveQueryData(
                &q.heap,
                D3D12_QUERY_TYPE_TIMESTAMP,
                0,
                self.labels.len() as u32 + 1,
                &q.back,
                0,
            );
        }
        self.ended = true;
    }
    fn before_submit(&mut self) {
        self.fence = None;
    }
    fn submitted(&mut self, fence: u64) {
        self.queued = self.queued.saturating_add(1);
        self.fence = Some(fence);
    }
    /// Caller excludes subsequent profiled submissions while this reads.
    /// Runtime callers hold Host::submitted; native tests own their queue.
    fn read(&mut self, completed: u64, frequency: u64) -> Option<Sample> {
        let fence = self.fence?;
        if !self.closed
            || self.queued == self.reported
            || frequency == 0
            || completed == u64::MAX
            || completed < fence
        {
            return None;
        }
        let q = self.queries.as_ref()?;
        let mut data = std::ptr::null_mut();
        let count = self.labels.len() + 1;
        // SAFETY: the latest submission of this recording completed, and
        // the caller's submission exclusion prevents any new GPU overwrite.
        let ticks = unsafe {
            q.back
                .Map(
                    0,
                    Some(&D3D12_RANGE {
                        Begin: 0,
                        End: count * 8,
                    }),
                    Some(&mut data),
                )
                .ok()?;
            let values = std::slice::from_raw_parts(data.cast::<u64>(), count).to_vec();
            q.back.Unmap(0, Some(&D3D12_RANGE { Begin: 0, End: 0 }));
            values
        };
        let coalesced = self.queued.saturating_sub(self.reported).saturating_sub(1);
        self.reported = self.queued;
        Some(Sample {
            serial: self.serial,
            fence,
            frequency,
            seen: self.seen,
            skip: self.config.skip,
            labels: self.labels.clone(),
            ticks,
            coalesced,
        })
    }
}

pub(super) struct Slot {
    selected: AtomicBool,
    recorder: Mutex<Recorder>,
}
impl Slot {
    fn new() -> Self {
        let serial = SERIAL.fetch_add(1, Relaxed);
        let config = config();
        Self {
            selected: AtomicBool::new(serial.is_multiple_of(config.every)),
            recorder: Mutex::new(Recorder::new(serial, config)),
        }
    }
    fn reset(&self) {
        let serial = SERIAL.fetch_add(1, Relaxed);
        let config = config();
        *self.recorder.lock().unwrap_or_else(|e| e.into_inner()) = Recorder::new(serial, config);
        self.selected.store(serial.is_multiple_of(config.every), Relaxed);
    }
}

pub(super) fn marker(
    slot: &OnceLock<Arc<Slot>>,
    list: &ID3D12GraphicsCommandList,
    label: impl FnOnce() -> String,
) {
    if !on() {
        return;
    }
    let slot = slot.get_or_init(|| {
        let slot = Arc::new(Slot::new());
        REGISTRY
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(Arc::downgrade(&slot));
        let _ = writer();
        slot
    });
    if slot.selected.load(Relaxed)
        && let Some(host) = host()
    {
        slot.recorder
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .marker(&host.device, list, label);
    }
}
pub(super) fn close(slot: &OnceLock<Arc<Slot>>, list: &ID3D12GraphicsCommandList) {
    if let Some(slot) = slot.get() {
        slot.recorder
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .close(list);
    }
}
pub(super) fn reset(slot: &OnceLock<Arc<Slot>>) {
    if let Some(slot) = slot.get() {
        slot.reset();
    }
}

/// Begins under Host::submitted, before ANY execution of these lists. Even
/// an un-signallable execution invalidates old readback readiness.
pub(super) struct Submission {
    slots: Vec<Arc<Slot>>,
}
impl Submission {
    pub(super) fn begin(runs: &[&HostList]) -> Self {
        let mut slots = Vec::new();
        if !on() {
            return Self { slots };
        }
        let mut seen = std::collections::HashSet::new();
        for run in runs {
            let Some(slot) = run.gpu_profile.get() else {
                continue;
            };
            if !seen.insert(Arc::as_ptr(slot) as usize) {
                continue;
            }
            let mut r = slot.recorder.lock().unwrap_or_else(|e| e.into_inner());
            if r.closed && r.queries.is_some() {
                r.before_submit();
                slots.push(slot.clone());
            }
        }
        Self { slots }
    }
    pub(super) fn finish(self, fence: Option<u64>) {
        if let Some(fence) = fence {
            for slot in self.slots {
                slot.recorder
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .submitted(fence);
            }
        }
    }
}

struct Sample {
    serial: u64,
    fence: u64,
    frequency: u64,
    seen: usize,
    skip: usize,
    labels: Vec<String>,
    ticks: Vec<u64>,
    coalesced: u64,
}
impl Sample {
    fn intervals(&self) -> Option<Vec<(f64, &str)>> {
        if self.ticks.len() != self.labels.len() + 1
            || self.frequency == 0
            || self.ticks.contains(&0)
            || self.ticks.windows(2).any(|p| p[1] < p[0])
        {
            return None;
        }
        Some(
            self.ticks
                .windows(2)
                .zip(&self.labels)
                .map(|(p, label)| {
                    (
                        (p[1] - p[0]) as f64 * 1000.0 / self.frequency as f64,
                        label.as_str(),
                    )
                })
                .collect(),
        )
    }
}

/// Only call while Host::submitted excludes new executions. No event,
/// wait or new queue signal is used by the profiler.
fn collect_locked(host: &Host) -> Vec<Sample> {
    if !on() {
        return Vec::new();
    }
    // SAFETY: plain, nonblocking queries on the host's direct queue/fence.
    let (completed, frequency) = unsafe {
        (
            host.fence.GetCompletedValue(),
            host.queue.GetTimestampFrequency().unwrap_or(0),
        )
    };
    if completed == u64::MAX || frequency == 0 {
        return Vec::new();
    }
    let slots: Vec<_> = {
        let mut registry = REGISTRY.lock().unwrap_or_else(|e| e.into_inner());
        registry.retain(|w| w.strong_count() > 0);
        registry.iter().filter_map(Weak::upgrade).collect()
    };
    slots
        .into_iter()
        .filter_map(|slot| slot.recorder.try_lock().ok()?.read(completed, frequency))
        .collect()
}
pub(super) fn completed_locked(host: &Host) {
    if !on() {
        return;
    }
    for sample in collect_locked(host) {
        if !writer().is_some_and(|sender| sender.try_send(sample).is_ok()) {
            DROPPED.fetch_add(1, Relaxed);
        }
    }
}

fn quoted(value: &str) -> String {
    let mut out = String::from("\"");
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c < ' ' => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
fn json(sample: &Sample, intervals: &[(f64, &str)]) -> String {
    let mut out = format!(
        "{{\"type\":\"gpu_intervals\",\"recording\":{},\"fence\":{},\"seen\":{},\"skip\":{},\"captured\":{},\"coalesced_submissions\":{},\"intervals\":[",
        sample.serial,
        sample.fence,
        sample.seen,
        sample.skip,
        intervals.len(),
        sample.coalesced
    );
    for (i, (ms, label)) in intervals.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write!(out, "{{\"ms\":{ms:.6},\"after_marker\":{}}}", quoted(label));
    }
    out.push_str("]}\n");
    out
}
fn write_row(file: &mut Option<std::fs::File>, bytes: &mut usize, row: &str) {
    if file.is_some() && bytes.saturating_add(row.len()) > FILE_LIMIT {
        *file = None;
        tracing::info!(
            file_bytes = *bytes,
            "GPU profile JSONL reached its 64 MiB cap; log summaries continue"
        );
    }
    if let Some(f) = file {
        match f.write_all(row.as_bytes()) {
            Ok(()) => *bytes += row.len(),
            Err(e) => tracing::warn!(error = %e, "GPU profile row could not be written"),
        }
    }
}
fn writer() -> Option<&'static mpsc::SyncSender<Sample>> {
    static WRITER: OnceLock<Option<mpsc::SyncSender<Sample>>> = OnceLock::new();
    WRITER.get_or_init(|| {
        let (tx, rx) = mpsc::sync_channel::<Sample>(64);
        let spawned = std::thread::Builder::new().name("victory-gpu-profile".into()).spawn(move || {
            let mut file = std::env::var_os("VICTORY_GPU_PROFILE_DIR").and_then(|dir| {
                let dir = std::path::PathBuf::from(dir);
                std::fs::create_dir_all(&dir).ok()?;
                let path = dir.join(format!("gpu-profile-{}.jsonl", std::process::id()));
                match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
                    Ok(file) => { tracing::info!(path = %path.display(), "sampled GPU profile output"); Some(file) }
                    Err(e) => { tracing::warn!(error = %e, "GPU profile file unavailable; reporting to log"); None }
                }
            });
            let mut file_bytes = 0usize;
            let mut last_buffers = std::time::Instant::now();
            loop {
                let mut samples = match rx.recv_timeout(Duration::from_millis(250)) {
                    Ok(sample) => vec![sample],
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        // The gate exists only while copying completed query
                        // values. Formatting, file I/O and logging happen later.
                        if let Some(host) = host() {
                            if let Ok(_gate) = host.submitted.try_lock() { collect_locked(host) }
                            else { Vec::new() }
                        } else { Vec::new() }
                    }
                };
                samples.extend(rx.try_iter().take(64));
                let mut longest = Vec::new();
                for sample in &samples {
                    let Some(intervals) = sample.intervals() else {
                        tracing::warn!(recording = sample.serial, "invalid sampled GPU timestamps ignored"); continue;
                    };
                    if file.is_some() { write_row(&mut file, &mut file_bytes, &json(sample, &intervals)); }
                    for (ms, label) in intervals { longest.push((ms, label, sample.serial)); }
                }
                longest.sort_by(|a, b| b.0.total_cmp(&a.0));
                for (ms, label, serial) in longest.into_iter().take(8) {
                    tracing::info!(ms, recording = serial, after_marker = label,
                        "sampled GPU interval (includes intervening helper/state work)");
                }
                if last_buffers.elapsed() >= Duration::from_secs(1) {
                    let rows = take_snapshots();
                    let mut line = String::from("{\"type\":\"snapshot_planning\",\"buffers\":[");
                    for (i, ((start, len), bytes)) in rows.iter().take(16).enumerate() {
                        if i > 0 { line.push(','); }
                        let _ = write!(line, "{{\"start\":\"{start:#x}\",\"buffer_bytes\":{len},\"requested_snapshot_bytes\":{bytes}}}");
                        tracing::info!(start = format_args!("{start:#x}"), buffer_bytes = len,
                            requested_snapshot_bytes = bytes, "profile: large CPU snapshot coverage planned");
                    }
                    line.push_str("]}\n");
                    if !rows.is_empty() { write_row(&mut file, &mut file_bytes, &line); }
                    let dropped = DROPPED.swap(0, Relaxed);
                    if dropped != 0 { tracing::info!(dropped, "GPU profile samples skipped by bounded resources/output queue"); }
                    last_buffers = std::time::Instant::now();
                }
            }
        });
        match spawned {
            Ok(_) => Some(tx),
            Err(e) => { tracing::warn!(error = %e, "GPU profile worker unavailable"); None }
        }
    }).as_ref()
}

type BufferMap = std::collections::HashMap<(u64, u64), u64>;
static SNAPSHOTS: [OnceLock<Mutex<BufferMap>>; 16] = [const { OnceLock::new() }; 16];
fn add_snapshot(map: &mut BufferMap, key: (u64, u64), bytes: u64) {
    if let Some(total) = map.get_mut(&key) {
        *total = total.saturating_add(bytes);
    } else if map.len() < 128 {
        map.insert(key, bytes);
    }
}
/// Counts planned unique snapshot coverage, not actual memory-copy time.
/// Only buffers of at least 1 MiB are included. No extra snapshots are taken.
pub(crate) fn snapshot_requested(start: u64, len: u64, bytes: usize) {
    if !on() || len < 1 << 20 || bytes == 0 {
        return;
    }
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    thread_local! { static PART: usize = NEXT.fetch_add(1, Relaxed) % SNAPSHOTS.len(); }
    let part = PART.try_with(|p| *p).unwrap_or(0);
    let shard = SNAPSHOTS[part].get_or_init(Mutex::default);
    add_snapshot(
        &mut shard.lock().unwrap_or_else(|e| e.into_inner()),
        (start, len),
        bytes as u64,
    );
}
fn take_snapshots() -> Vec<((u64, u64), u64)> {
    let mut combined = BufferMap::new();
    for shard in &SNAPSHOTS {
        if let Some(shard) = shard.get() {
            for (key, bytes) in shard.lock().unwrap_or_else(|e| e.into_inner()).drain() {
                let total = combined.entry(key).or_insert(0);
                *total = total.saturating_add(bytes);
            }
        }
    }
    let mut rows: Vec<_> = combined.into_iter().collect();
    rows.sort_unstable_by_key(|r| std::cmp::Reverse(r.1));
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn limits_and_json_strings_are_bounded_and_escaped() {
        assert_eq!(number(Some("0"), 32, 1, 4096), 32);
        assert_eq!(number(Some("99999"), 128, 16, 512), 128);
        assert_eq!(number(Some("64"), 128, 16, 512), 64);
        assert_eq!(
            quoted("a\"\\\n\r\t\u{1}é"),
            "\"a\\\"\\\\\\n\\r\\t\\u0001é\""
        );
    }
    #[test]
    fn timestamp_validation_and_intervals_keep_marker_attribution_explicit() {
        let mut s = Sample {
            serial: 1,
            fence: 4,
            frequency: 1000,
            seen: 5,
            skip: 1,
            labels: vec!["draw".into(), "argument clamp".into()],
            ticks: vec![10, 20, 50],
            coalesced: 2,
        };
        assert_eq!(
            s.intervals().unwrap(),
            [(10.0, "draw"), (30.0, "argument clamp")]
        );
        let text = json(&s, &s.intervals().unwrap());
        assert!(text.contains("\"coalesced_submissions\":2"));
        assert!(text.contains("\"after_marker\":\"argument clamp\""));
        s.ticks[1] = 0;
        assert!(s.intervals().is_none());
        s.ticks[1] = 99;
        assert!(s.intervals().is_none());
        s.ticks[1] = 20;
        s.frequency = 0;
        assert!(s.intervals().is_none());
    }
    #[test]
    fn sampled_queries_and_repeated_execution_are_safe_on_warp_and_hardware() {
        use std::sync::atomic::AtomicUsize;
        for software in [true, false] {
            let Some(gpu) = crate::indirect::tests::WarpHarness::on(software) else {
                continue;
            };
            // SAFETY: this fixture exclusively owns its queue and recording.
            unsafe {
                let queue: ID3D12CommandQueue = gpu
                    .device
                    .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC {
                        Type: D3D12_COMMAND_LIST_TYPE_DIRECT,
                        ..Default::default()
                    })
                    .unwrap();
                let allocator: ID3D12CommandAllocator = gpu
                    .device
                    .CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)
                    .unwrap();
                let list: ID3D12GraphicsCommandList = gpu
                    .device
                    .CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None)
                    .unwrap();
                let fence: ID3D12Fence = gpu.device.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
                let event = CreateEventW(None, false, false, None).unwrap();
                let (src, ptr, _) = gpu.shared_buffer(256);
                let (dst, out, _) = gpu.shared_buffer(256);
                ptr.cast::<u32>().write(0x1234abcd);
                let mut r = Recorder::new(
                    7,
                    Config {
                        every: 1,
                        commands: 2,
                        skip: 1,
                    },
                );
                let evaluated = AtomicUsize::new(0);
                r.marker(&gpu.device, &list, || {
                    evaluated.fetch_add(1, Relaxed);
                    "skipped".into()
                });
                r.marker(&gpu.device, &list, || {
                    evaluated.fetch_add(1, Relaxed);
                    "copy".into()
                });
                list.CopyBufferRegion(&dst, 0, &src, 0, 4);
                r.marker(&gpu.device, &list, || {
                    evaluated.fetch_add(1, Relaxed);
                    "after copy".into()
                });
                r.marker(&gpu.device, &list, || {
                    evaluated.fetch_add(1, Relaxed);
                    "clipped".into()
                });
                r.close(&list);
                list.Close().unwrap();
                assert_eq!(evaluated.load(Relaxed), 2);
                let native = [Some(list.cast::<ID3D12CommandList>().unwrap())];
                assert!(
                    r.read(0, 1).is_none(),
                    "unsubmitted queries must not be read"
                );
                r.before_submit();
                queue.ExecuteCommandLists(&native);
                queue.Signal(&fence, 1).unwrap();
                r.submitted(1);
                r.before_submit();
                assert!(
                    r.read(1, 1).is_none(),
                    "a future execution invalidates old readiness"
                );
                queue.ExecuteCommandLists(&native);
                queue.Signal(&fence, 2).unwrap();
                r.submitted(2);
                assert!(r.read(1, 1).is_none());
                assert!(r.read(u64::MAX, 1).is_none());
                fence.SetEventOnCompletion(2, event).unwrap();
                WaitForSingleObject(event, INFINITE);
                let frequency = queue.GetTimestampFrequency().unwrap();
                let sample = r
                    .read(fence.GetCompletedValue(), frequency)
                    .expect("completed sample");
                assert!(sample.intervals().is_some());
                assert_eq!(sample.coalesced, 1);
                assert_eq!(sample.labels, ["copy", "after copy"]);
                assert_eq!(out.cast::<u32>().read(), 0x1234abcd);
                assert!(
                    r.read(2, frequency).is_none(),
                    "do not report the same execution twice"
                );
                windows::Win32::Foundation::CloseHandle(event).unwrap();
            }
        }
    }
    #[test]
    fn snapshot_metadata_is_bounded_and_existing_keys_keep_accumulating() {
        let mut map = BufferMap::new();
        for n in 0..200 {
            add_snapshot(&mut map, (n, 4096), 8);
        }
        assert_eq!(map.len(), 128);
        add_snapshot(&mut map, (0, 4096), 9);
        assert_eq!(map[&(0, 4096)], 17);
    }
    #[test]
    fn faults_only_markers_profile_without_disabling_async_submission() {
        const CHILD: &str = "VICTORY_PROFILE_TEST_CHILD";
        if std::env::var_os(CHILD).is_none() {
            let dir = tempfile::tempdir().unwrap();
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["host::gpu_profile::tests::faults_only_markers_profile_without_disabling_async_submission", "--exact", "--nocapture", "--test-threads=1"])
                .env(CHILD, "1").env("VICTORY_GPU_PROFILE", "1")
                .env("VICTORY_GPU_PROFILE_EVERY", "1").env("VICTORY_GPU_PROFILE_COMMANDS", "16")
                .env("VICTORY_GPU_TIMING", "0").env("VICTORY_D3D12_DRED", "faults")
                .env("VICTORY_LATE_WAIT", "3").env("VICTORY_GPU_PROFILE_DIR", dir.path())
                .output().unwrap();
            assert!(
                output.status.success(),
                "{}\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            let paths: Vec<_> = std::fs::read_dir(dir.path())
                .unwrap()
                .filter_map(Result::ok)
                .map(|p| p.path())
                .collect();
            assert_eq!(paths.len(), 1);
            let data = std::fs::read_to_string(&paths[0]).unwrap();
            assert!(data.contains("\"type\":\"gpu_intervals\""), "{data}");
            assert!(data.contains("profile copy"), "{data}");
            return;
        }
        let Some(host) = host() else {
            panic!("native GPU host required by this test")
        };
        assert!(
            super::super::late(),
            "GPU_PROFILE and legacy timing=0 must preserve async submission"
        );
        assert!(!super::super::dred_on());
        let list = host.new_list().unwrap();
        let (src, data) = host.shared_buffer(256).unwrap();
        let (dst, read) = host.shared_buffer(256).unwrap();
        // SAFETY: live mapped buffers and an open command list.
        unsafe {
            data.cast::<u32>().write(1234);
        }
        list.note_op(|| "profile copy".into());
        unsafe {
            list.list.CopyBufferRegion(&dst, 0, &src, 0, 4);
        }
        list.note_op(|| "after profile copy".into());
        list.close();
        assert!(
            list.notes.lock().unwrap().is_empty(),
            "DRED marker capture should remain off"
        );
        host.execute_sync_internal(&list);
        // Exercise the real asynchronous submission hook too, rather than
        // only checking that its policy flag stayed enabled. Keep all native
        // resources alive and wait on the fixture's fence before inspecting.
        let (submitted, sent) = host
            .submit(&[&list], &[], true, None, None)
            .ahead
            .expect("profiled list must retain the asynchronous submission path");
        unsafe {
            host.fence
                .SetEventOnCompletion(*submitted, host.event)
                .unwrap();
            WaitForSingleObject(host.event, INFINITE);
        }
        completed_locked(host);
        if let Some(plan) = sent.card {
            host.card_done(plan);
        }
        if let Some(own) = sent.own {
            own.landed();
        }
        drop(submitted);
        unsafe {
            assert_eq!(read.cast::<u32>().read(), 1234);
        }
        let dir = std::path::PathBuf::from(std::env::var_os("VICTORY_GPU_PROFILE_DIR").unwrap());
        let path = dir.join(format!("gpu-profile-{}.jsonl", std::process::id()));
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        while std::time::Instant::now() < deadline {
            if std::fs::read_to_string(&path).is_ok_and(|s| {
                s.lines()
                    .filter(|line| line.contains("profile copy"))
                    .count()
                    >= 2
            }) {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("background GPU profile output was not delivered");
    }
}
