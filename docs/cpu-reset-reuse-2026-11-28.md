# Bounded CPU work-buffer reuse — November 28, 2026

## Scope and status

This candidate targets allocation work during `HostList::reset`. Previously
reset replaced every deferred-work container with a fresh default, freeing
its backing storage. The optional reuse path drops every vector element but
keeps some small CPU allocations for the next recording. It does not change
shader translations, texture residency, command ordering, barriers or fences.

`VICTORY_DEFERRED_REUSE=1` enables it in a newly built runtime. It is **off by
default**. Existing launch settings and the preserved control executable have
not been changed. This is not a measured FPS or crash fix.

## Memory and ownership

A shared budget across the reused vectors retains at most 16 KiB of payload
capacity per host list, excluding allocator metadata. Active recordings can
grow normally; oversized allocations are freed whole at reset. There is no
new global cache or background worker. The per-list bound is not a global
memory limit; 1,500 lists could retain up to about 23.4 MiB of extra payload.

The reused vectors are empty. Recorded shadows, callbacks, COM resources,
DLSS owners, constants and readback buffer references are released. Hash
sets, cached epochs, descriptor aliases and other per-recording state still
reset. The constant-write version advances, including wraparound.

Upload buffers and plane-upload chunks remain under the existing `Deferred`
destructor, which updates accounting and returns chunks. Texture readbacks
still escape reset temporarily and are released only after the old native
command list is reset, as before.

## Validation and resource limit

- Five standalone helper tests passed.
- A lightweight harness extracted the actual `Deferred` fields, reset
  method, destructor and two regression tests from the source. Together
  with the helper/range tests and an extra upload/readback ownership test,
  it passed **12 tests**, with one unrelated benchmark ignored. Native GPU
  resource types in this harness are stand-ins: this does not validate D3D12.
- The real GPU-crate test build used one BelowNormal job and a RAM guard.
  It was stopped by that guard after about 170 seconds when system free
  physical memory fell below 2.5 GiB. No native integration-test result is
  claimed. The main game executable was not rebuilt or replaced.
- No game or new visual check was launched for this batch.

The remaining gate is a full integration build/test after RAM is available,
then a recorded comparison of the same scene and settings with this switch
alone off/on. Compare allocation/reset CPU cost, rendered frame times,
private/resident memory and crashes. The change should remain disabled if
it does not provide a repeatable benefit without regressions.

## Findings from existing logs

The prior control sampled a median 15.08 GiB of private process memory and
4.57 GiB resident. Windows free physical memory reached about 0.49 GiB and
system commit headroom about 0.65 GiB. System page-in counters increased,
but they are system-wide and do not attribute paging to this game alone.
The configured 4,685 MiB hard working-set ceiling is confirmed in code and
logs. The laptop notes report no benefit from 5,000 MiB on their machine;
this batch does not raise the ceiling speculatively.

The earlier refresh-only run ended with device-hung error `0x887A0006`.
The runs have differing draw counts and are not established as scene-matched,
so their FPS difference and that hang do not prove a refresh-coverage cause.
That experiment stays disabled. Relay mode 2 already waits for a prefix of
landed lists at the list-count limit; adding that behavior again would not
be a new optimization.

Detailed logs, the stopped build's resource report, source backup and the
isolated patch are in the batch referenced by `work/active-cpu-reuse.txt`.
