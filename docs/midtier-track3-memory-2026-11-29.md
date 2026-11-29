# Mid-tier roadmap, Track 3 (memory): measurement only, November 29, 2026

RTX 4060 8 GB, Ryzen 5 5600, 16 GB RAM. Data: `memory.jsonl` (system counters every second) and
`copystat` / `stutter:` lines of `work\midtier-track0-20261129-172157\run-20261129-172855`
(about 460 s, standing cell from about 330 s).

## Findings

| Question | Answer |
|---|---|
| Is the PC paging while standing? | No. System page reads: 13-98 a second (median about 3), about 50-1,000 input pages a second (under 4 MB/s) from 210 s on. Peak during loading: 213 reads/s, 3,332 pages/s (about 13 MB/s) at 120-150 s |
| Is paging behind the stutter lines? | No. At the 24 `stutter:` lines after 200 s the system read about 5 pages a second (median 3 overall); longest frame 450 ms median, 580 max. No link |
| How tight is free RAM? | 16 GB PC: private 15.3-16.4 GiB, resident held at 5.08 GiB (cap 5,197 MB). Free RAM was 0.16 GiB at 60-90 s (loading), 1.4-1.9 GiB when standing. Commit 32.9 GB of a 46 GB limit |
| Owners of the host's part | copies of title memory 2.4 GB (9,014 alive), host textures 2.1 GB (25,521), staging 51 MB, snapshots 29 MB. Upload buffers made so far 16.7 GB, reused |

## Verdict

No source change. Standing memory is not a stutter source on this scene, and the resident cap already
holds. The one weak point is the loading peak: free RAM fell to 0.16 GiB. It did not page heavily or
crash in any of this session's runs (monitor guard at 768 MiB commit headroom, which is commit, not
free RAM). A bound on loading-time growth is the only idea left; it has no evidence of harm yet and is
not done.

## Limits

One scene, one run, system-wide counters (all processes, not only the game). Walking phases and
other scenes not examined. Private bytes under 14 GiB stay unreachable by trimming host copies
(see `docs/midtier-track1-2026-11-29.md`).
