//! Deterministic valid streams for bit-exact CPU/compute comparisons.
use super::*;
use std::collections::VecDeque;

fn fragment(t: &Tables, width: u8, syms: &[u8], reset: bool) -> Vec<u8> {
    let shape = (0..16)
        .find(|&shape| {
            syms.iter().all(|&s| {
                let b = if s == 0 {
                    0
                } else {
                    (8 - s.leading_zeros()) as usize
                };
                t.models[usize::from(width) * 16 + shape].buckets[b].eff_freq != 0
            })
        })
        .expect("a model for fixture symbols");
    let model = &t.models[usize::from(width) * 16 + shape];
    let mut x = LOW;
    let mut payload = Vec::new();
    for &s in syms.iter().rev() {
        let b = if s == 0 {
            0
        } else {
            (8 - s.leading_zeros()) as usize
        };
        let e = model.buckets[b];
        let f = u32::from(e.eff_freq);
        let start = u32::from(e.eff_start) + (u32::from(s) - u32::from(e.base_sym)) * f;
        while x >= f << 16 {
            payload.push(x as u8);
            x >>= 8;
        }
        x = ((x / f) << 16) + x % f + start;
    }
    payload.extend_from_slice(&x.to_le_bytes());
    payload.reverse();
    assert!(!payload.is_empty() && payload.len() <= 65792);
    let mut out = vec![shape as u8 | if reset { 0x10 } else { 0 }];
    if payload.len() > 256 {
        out[0] |= 0x20;
        let n = payload.len() - 257;
        out.extend([n as u8, (n >> 8) as u8]);
    } else {
        out.push((payload.len() - 1) as u8);
    }
    out.extend(payload);
    out
}

/// BC4/BC5 chunks with dictionary/history references, long fragments and resets.
pub fn make(t: &Tables, bc: u8, blocks: usize, chunk: usize, mut seed: u32) -> Vec<u8> {
    assert!(matches!(bc, 4 | 5) && blocks > 0 && chunk > 0);
    let widths = if bc == 4 { BC4_WIDTHS } else { BC5_WIDTHS };
    let per = if bc == 4 { 1 } else { 2 };
    let mut expected = vec![vec![0u8; 12 * per]; blocks];
    for r in &mut expected {
        for j in 0..12 {
            for sub in 0..per {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                r[j * per + sub] = (seed & ((1u32 << (widths[j] + 1)) - 1)) as u8;
            }
        }
    }
    let mut q: Vec<VecDeque<u8>> = (0..12)
        .map(|j| {
            let syms: Vec<u8> = expected
                .iter()
                .flat_map(|r| r[j * per..j * per + per].iter().copied())
                .collect();
            let mut encoded = Vec::new();
            for syms in syms.chunks(chunk) {
                encoded.extend(fragment(t, widths[j], syms, true));
            }
            // Finish reset state before entering the non-reset parked fragment.
            encoded.extend(fragment(t, widths[j], &[], false));
            encoded.extend([0, 1, 0, 0]);
            encoded.into()
        })
        .collect();
    let mut lanes = [Lane::new(); 12];
    let (mut done, mut sub, mut at) = (0u32, 0, 0);
    let mut src = Vec::new();
    let mut actual = vec![vec![0u8; 12 * per]; blocks];
    for _ in 0..(blocks * 1000 + 10000) {
        let mut taken = 0;
        for j in 0..12 {
            let l = &mut lanes[j];
            let before = taken;
            if !l.stalled {
                l.step_slow(widths[j], t);
            }
            let waiting = l.out >= 0 && done & (1 << j) != 0;
            if l.need && !waiting && taken < 8 {
                let b = q[j].pop_front().unwrap_or_else(|| panic!("fixture input: BC{bc}, blocks={blocks}, chunk={chunk}, lane={j}, block={at}, sub={sub}"));
                src.push(b);
                l.latch = i16::from(b);
                taken += 1;
            }
            l.stalled = (l.need && before >= 8) || waiting;
            if !l.stalled && l.out >= 0 {
                actual[at][j * per + sub] = l.out as u8;
                l.out = NONE;
                done |= 1 << j;
            }
        }
        if done == 4095 {
            done = 0;
            sub += 1;
            if sub == per {
                sub = 0;
                at += 1;
            }
            if at == blocks {
                assert_eq!(actual, expected);
                return src;
            }
        }
    }
    panic!("fixture failed to terminate");
}
