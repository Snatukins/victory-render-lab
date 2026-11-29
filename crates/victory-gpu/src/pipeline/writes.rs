//! Conservative per-binding buffer-write metadata, independent of cached DXIL.
//! A failed proof keeps all existing write declarations. No byte ranges are
//! shortened: only a binding proven read-only avoids snapshot/copyback work.
use std::sync::OnceLock;
use victory_shader::resource::{Resources, Source};
use victory_shader::{NativeProgram, ResourceType, RootType};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Binding {
    Root(u8),
    Table(u8, u32),
}
#[derive(Default, Debug)]
pub(crate) enum Writes {
    #[default]
    All,
    Known(Vec<Binding>),
}
impl Writes {
    pub(crate) fn for_container(container: &[u8]) -> Self {
        static ON: OnceLock<bool> = OnceLock::new();
        if !*ON.get_or_init(|| std::env::var_os("VICTORY_WRITE_BINDINGS").is_some_and(|v| v == "1"))
        {
            return Self::All;
        }
        let Some(dir) = DIR.get() else {
            return Self::All;
        };
        let key = *blake3::hash(container).as_bytes();
        load(dir, &key).unwrap_or(Self::All)
    }
    pub(crate) fn table(&self, slot: u8, dword: u32) -> bool {
        match self {
            Self::All => true,
            Self::Known(w) => w.contains(&Binding::Table(slot, dword)),
        }
    }
    pub(crate) fn root(&self, slot: u8) -> bool {
        match self {
            Self::All => true,
            Self::Known(w) => w.contains(&Binding::Root(slot)),
        }
    }
}
pub(crate) fn tracks(stage_stores: bool, binding_stores: bool, skip_read_only: bool) -> bool {
    stage_stores && binding_stores || !skip_read_only
}

fn binding(native: &NativeProgram, res: &Resources, source: &Source) -> Option<Binding> {
    match source {
        Source::Loaded { load, first } => {
            let a = res.scalar.iter().find(|a| a.0 == *load)?.1;
            if a.dynamic.is_some() || a.offset % 4 != 0 {
                return None;
            }
            let rp = native.layout.get(a.param)?;
            if rp.root != RootType::Table {
                return None;
            }
            let dword = (a.offset / 4).checked_add(u32::from(*first))?;
            native
                .used
                .iter()
                .any(|u| {
                    u.kind == ResourceType::Uav
                        && u.root == RootType::Table
                        && u.slot == rp.slot
                        && u.user_data == rp.user_data
                        && u.table_offset_dwords == dword
                })
                .then_some(Binding::Table(rp.slot, dword))
        }
        Source::Built { address, .. } => {
            let rp = native.layout.get(address.param)?;
            (rp.root == RootType::Descriptor
                && native.used.iter().any(|u| {
                    u.kind == ResourceType::Uav
                        && u.root == RootType::Descriptor
                        && u.slot == rp.slot
                        && u.user_data == rp.user_data
                }))
            .then_some(Binding::Root(rp.slot))
        }
        _ => None,
    }
}
static DIR: OnceLock<std::path::PathBuf> = OnceLock::new();
// Bump v1/VWB1 when the analysis or its encoding changes semantically.
// Translator changes already carry their own mandatory version bump.
fn proof_dir(base: &std::path::Path) -> std::path::PathBuf {
    base.join(format!(
        "binding-writes-v1-t{}",
        victory_shader::TRANSLATOR_VERSION
    ))
}
pub(crate) fn use_folder(dir: std::path::PathBuf) {
    let _ = DIR.set(proof_dir(&dir));
}

fn encode(key: &[u8; 32], writes: &Writes) -> Vec<u8> {
    let mut out = b"VWB1".to_vec();
    out.extend_from_slice(key);
    match writes {
        Writes::All => out.extend_from_slice(&u32::MAX.to_le_bytes()),
        Writes::Known(keys) => {
            out.extend_from_slice(&(keys.len() as u32).to_le_bytes());
            for b in keys {
                match *b {
                    Binding::Root(slot) => {
                        out.extend_from_slice(&[0, slot]);
                        out.extend_from_slice(&0u32.to_le_bytes());
                    }
                    Binding::Table(slot, dword) => {
                        out.extend_from_slice(&[1, slot]);
                        out.extend_from_slice(&dword.to_le_bytes());
                    }
                }
            }
        }
    }
    let hash = blake3::hash(&out);
    out.extend_from_slice(hash.as_bytes());
    out
}
fn decode(key: &[u8; 32], bytes: &[u8]) -> Option<Writes> {
    if bytes.len() < 72 || bytes.get(..4)? != b"VWB1" || bytes.get(4..36)? != key {
        return None;
    }
    let end = bytes.len() - 32;
    if blake3::hash(&bytes[..end]).as_bytes() != &bytes[end..] {
        return None;
    }
    let count = u32::from_le_bytes(bytes.get(36..40)?.try_into().ok()?);
    if count == u32::MAX {
        return (end == 40).then_some(Writes::All);
    }
    if count > 4096 || end != 40 + count as usize * 6 {
        return None;
    }
    let mut keys = Vec::with_capacity(count as usize);
    for item in bytes[40..end].chunks_exact(6) {
        let n = u32::from_le_bytes(item[2..].try_into().ok()?);
        keys.push(match item[0] {
            0 if n == 0 => Binding::Root(item[1]),
            1 => Binding::Table(item[1], n),
            _ => return None,
        });
    }
    Some(Writes::Known(keys))
}
fn path(dir: &std::path::Path, key: &[u8; 32]) -> std::path::PathBuf {
    dir.join(blake3::Hash::from(*key).to_hex().to_string() + ".bwp")
}
fn load(dir: &std::path::Path, key: &[u8; 32]) -> Option<Writes> {
    let file = path(dir, key);
    if std::fs::metadata(&file).ok()?.len() > 32 * 1024 {
        return None;
    }
    decode(key, &std::fs::read(file).ok()?)
}
fn store(dir: &std::path::Path, key: &[u8; 32], writes: &Writes) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let file = path(dir, key);
    let tmp = file.with_extension(format!("{}.tmp", std::process::id()));
    std::fs::write(&tmp, encode(key, writes))?;
    if let Err(e) = std::fs::rename(&tmp, &file) {
        let _ = std::fs::remove_file(&tmp);
        if !file.exists() {
            return Err(e);
        }
    }
    Ok(())
}

fn analyse(native: &NativeProgram) -> Writes {
    use victory_shader::gfx10::Encoding;
    if !super::stores(native) {
        return Writes::Known(Vec::new());
    }
    if native.code.len() > 16 << 10 {
        return Writes::All;
    }
    let Ok(p) = victory_shader::spill::build(native) else {
        return Writes::All;
    };
    if p.blocks
        .iter()
        .any(|b| matches!(b.exit, victory_shader::ir::Exit::Indirect))
    {
        return Writes::All;
    }
    // Lane-dependent origins that need structurisation remain conservative.
    // A scalar/root/table proof does not need the expensive CFG transformation.
    let Ok(res) = victory_shader::resource::track(&p, &native.layout, native.stage, None) else {
        return Writes::All;
    };
    let mut writes = Vec::new();
    for (b, block) in p.blocks.iter().enumerate() {
        for (i, inst) in block.insts.iter().enumerate() {
            let name = inst.name();
            if inst.machine.name().is_none() || matches!(name, "s_setpc_b64" | "s_swappc_b64") {
                return Writes::All;
            }
            if !matches!(
                inst.machine.encoding,
                Encoding::Mubuf
                    | Encoding::Mtbuf
                    | Encoding::Smem
                    | Encoding::Flat
                    | Encoding::Global
            ) {
                continue;
            }
            if !(name.contains("store") || name.contains("atomic")) || name.contains("scratch") {
                continue;
            }
            // Raw-address stores can alias any view. Keep the full fallback.
            if matches!(inst.machine.encoding, Encoding::Flat | Encoding::Global) {
                return Writes::All;
            }
            let Some(desc) = res
                .descriptors
                .iter()
                .find(|d| d.site == (b, i) && d.role == victory_shader::resource::Role::Resource)
            else {
                return Writes::All;
            };
            let leaves = desc.source.leaves();
            if leaves.is_empty() {
                return Writes::All;
            }
            for source in leaves {
                let Some(key) = binding(native, &res, source) else {
                    return Writes::All;
                };
                if !writes.contains(&key) {
                    writes.push(key);
                }
            }
        }
    }
    Writes::Known(writes)
}
#[cfg(feature = "diagnostics")]
static SKIPPED: [std::sync::atomic::AtomicU64; 2] =
    [const { std::sync::atomic::AtomicU64::new(0) }; 2];
#[cfg(feature = "diagnostics")]
pub(crate) fn skipped(bytes: u64) {
    use std::sync::atomic::Ordering::Relaxed;
    SKIPPED[0].fetch_add(1, Relaxed);
    SKIPPED[1].fetch_add(bytes, Relaxed);
}
#[cfg(feature = "diagnostics")]
pub(crate) fn report() {
    use std::sync::atomic::Ordering::Relaxed;
    let views = SKIPPED[0].swap(0, Relaxed);
    let bytes = SKIPPED[1].swap(0, Relaxed);
    if views != 0 {
        tracing::info!(
            views,
            bytes,
            "buffer UAV write declarations omitted by per-binding proof (interval)"
        );
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use victory_shader::{HwStage, RootParam, UsedResource};
    fn program(offset: u32) -> NativeProgram {
        let words = [
            0xBE8C_0309u32,
            0xBE8D_0380,
            0xF408_0006,
            0xFA00_0000 | offset,
            0xE078_1000,
            0x8000_0007,
            0xBF81_0000,
        ];
        NativeProgram {
            stage: HwStage::Cs,
            wave64: false,
            vgprs: 32,
            layout: vec![RootParam {
                root: RootType::Table,
                table_offset_dwords: 0,
                sgprs: 1,
                base_register: 0,
                user_data: 9,
                slot: 0,
            }],
            used: [0, 8]
                .into_iter()
                .map(|offset| UsedResource {
                    kind: ResourceType::Uav,
                    root: RootType::Table,
                    table_offset_dwords: offset,
                    lower_bound: offset / 8,
                    stride: 0,
                    dwords: 4,
                    user_data: 9,
                    slot: 0,
                })
                .collect(),
            io: victory_shader::native::StageIo::Cs(victory_shader::native::ComputeIo {
                rsrc2: 32,
                threads: [32, 1, 1],
            }),
            code: words.iter().flat_map(|w| w.to_le_bytes()).collect(),
        }
    }
    #[test]
    fn stores_mark_only_the_proven_descriptor_and_keep_other_uavs_read_only() {
        let a = analyse(&program(0));
        assert!(matches!(a, Writes::Known(_)), "{a:?}");
        assert!(a.table(0, 0));
        assert!(!a.table(0, 8));
        let b = analyse(&program(32));
        assert!(!b.table(0, 0));
        assert!(b.table(0, 8));
    }
    #[test]
    fn missing_or_dynamic_descriptor_origins_keep_full_write_tracking() {
        let mut p = program(0);
        p.used.clear();
        assert!(matches!(analyse(&p), Writes::All));
        let mut p = program(0);
        p.code = vec![255; 3];
        assert!(matches!(analyse(&p), Writes::All));
        let p = program(0);
        let mut r = Resources::default();
        r.scalar = vec![(
            (0, 0),
            victory_shader::resource::Address {
                param: 0,
                offset: 0,
                dynamic: Some(victory_shader::ir::Value(5)),
            },
        )];
        assert!(
            binding(
                &p,
                &r,
                &Source::Loaded {
                    load: (0, 0),
                    first: 0
                }
            )
            .is_none()
        );
    }
    #[test]
    fn cached_proofs_are_container_keyed_checked_and_fail_closed() {
        let dir = tempfile::tempdir().unwrap();
        let key = [7; 32];
        let proof = analyse(&program(0));
        store(dir.path(), &key, &proof).unwrap();
        let got = load(dir.path(), &key).unwrap();
        assert!(got.table(0, 0));
        assert!(!got.table(0, 8));
        let mut bytes = encode(&key, &proof);
        assert!(decode(&[8; 32], &bytes).is_none());
        bytes[40] ^= 1;
        assert!(decode(&key, &bytes).is_none());
        assert!(decode(&key, &bytes[..bytes.len() - 1]).is_none());
        assert!(matches!(
            decode(&key, &encode(&key, &Writes::All)),
            Some(Writes::All)
        ));
    }

    #[test]
    fn disabling_write_skip_restores_full_tracking_even_with_a_read_only_proof() {
        assert!(!tracks(true, false, true));
        assert!(tracks(true, true, true));
        assert!(!tracks(false, true, true));
        assert!(tracks(true, false, false));
        assert!(tracks(false, false, false));
    }

    #[test]
    #[ignore = "fresh-process runtime proof-cache check; requires VICTORY_WRITE_BINDINGS=1"]
    fn runtime_loads_proofs_and_falls_back_when_missing_or_damaged() {
        assert_eq!(std::env::var("VICTORY_WRITE_BINDINGS").as_deref(), Ok("1"));
        let dir = tempfile::tempdir().unwrap();
        use_folder(dir.path().to_owned());
        let data = b"the runtime does not analyse this container";
        let key = *blake3::hash(data).as_bytes();
        assert!(matches!(Writes::for_container(data), Writes::All));
        let folder = proof_dir(dir.path());
        store(&folder, &key, &Writes::Known(vec![Binding::Table(0, 0)])).unwrap();
        let proof = Writes::for_container(data);
        assert!(proof.table(0, 0));
        assert!(!proof.table(0, 8));
        std::fs::write(path(&folder, &key), b"truncated").unwrap();
        assert!(matches!(Writes::for_container(data), Writes::All));
    }

    #[test]
    fn known_read_only_metadata_never_changes_unknown_fallback_policy() {
        let all = Writes::All;
        assert!(all.table(0, 0));
        assert!(all.root(7));
        let read_only = Writes::Known(vec![]);
        assert!(!read_only.table(0, 0));
        assert!(!read_only.root(7));
    }
}

/// Results of a bounded offline pass; runtime does not run this analysis.
#[derive(Debug, Default)]
pub struct ProofReport {
    pub scanned: usize,
    pub eligible: usize,
    pub cached: usize,
    pub proved: usize,
    pub read_only_bindings: usize,
    pub fallback: usize,
    pub seconds: f64,
}
pub(crate) fn prepare_recorded(
    book: &std::path::Path,
    dir: &std::path::Path,
    limit: usize,
    budget: std::time::Duration,
) -> std::io::Result<ProofReport> {
    use std::io::Read;
    let mut input = std::io::BufReader::new(std::fs::File::open(book)?);
    let proof_dir = proof_dir(dir);
    let mut head = [0u8; 37];
    let mut report = ProofReport::default();
    let began = std::time::Instant::now();
    while report.scanned < limit && began.elapsed() < budget {
        match input.read_exact(&mut head) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(e),
        }
        let len = u32::from_le_bytes(head[33..37].try_into().unwrap()) as usize;
        if len > 64 << 20 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "unreasonable recorded container size",
            ));
        }
        let key: [u8; 32] = head[1..33].try_into().unwrap();
        report.scanned += 1;
        if load(&proof_dir, &key).is_some() {
            input.seek_relative(len as i64)?;
            report.cached += 1;
            continue;
        }
        let mut data = vec![0u8; len];
        input.read_exact(&mut data)?;
        if blake3::hash(&data).as_bytes() != &key {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "recorded shader hash mismatch",
            ));
        }
        let Ok(c) = victory_shader::Container::parse(&data) else {
            continue;
        };
        let Some(part) = c
            .part(victory_shader::FourCC::DXIL)
            .or(c.part(victory_shader::FourCC::ACCC))
        else {
            continue;
        };
        let Ok(programs) = victory_shader::native_programs(part.data) else {
            continue;
        };
        let [native] = programs.as_slice() else {
            continue;
        };
        let uavs: Vec<_> = native
            .used
            .iter()
            .filter(|u| u.kind == ResourceType::Uav)
            .collect();
        if uavs.len() < 2 || !super::stores(native) {
            continue;
        }
        report.eligible += 1;
        let proof = analyse(native);
        match &proof {
            Writes::All => report.fallback += 1,
            Writes::Known(_) => {
                report.proved += 1;
                report.read_only_bindings += uavs
                    .iter()
                    .filter(|u| match u.root {
                        RootType::Table => !proof.table(u.slot, u.table_offset_dwords),
                        RootType::Descriptor => !proof.root(u.slot),
                        _ => false,
                    })
                    .count();
            }
        }
        store(&proof_dir, &key, &proof)?;
        if report.scanned.is_multiple_of(250) {
            tracing::info!(
                scanned = report.scanned,
                cached = report.cached,
                proved = report.proved,
                "preparing buffer-write proofs offline"
            );
        }
    }
    report.seconds = began.elapsed().as_secs_f64();
    Ok(report)
}
#[cfg(test)]
mod audit {
    #[test]
    #[ignore = "offline audit of recorded containers; requires VICTORY_WRITE_AUDIT_DIR"]
    fn recorded_shader_binding_proofs() {
        let dir = std::path::PathBuf::from(
            std::env::var_os("VICTORY_WRITE_AUDIT_DIR").expect("pipeline cache directory"),
        );
        let out = std::path::PathBuf::from(
            std::env::var_os("VICTORY_WRITE_AUDIT_OUTPUT").expect("audit output"),
        );
        let limit = std::env::var("VICTORY_WRITE_AUDIT_LIMIT")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(10000);
        let r = super::prepare_recorded(
            &dir.join("known-shaders.bin"),
            &dir,
            limit,
            std::time::Duration::from_secs(120),
        )
        .unwrap();
        let text = format!(
            "{{\"scanned\":{},\"eligible\":{},\"cached\":{},\"proved\":{},\"read_only_bindings\":{},\"fallback\":{},\"seconds\":{}}}",
            r.scanned, r.eligible, r.cached, r.proved, r.read_only_bindings, r.fallback, r.seconds
        );
        std::fs::write(out, &text).unwrap();
        println!("{text}");
        assert!(r.scanned > 0);
    }
}
