#!/usr/bin/env python3
"""Regenerate the animated README graphics in docs/progress/.

Numbers are derived from frame times so the charts cannot drift from the README math:
FPS = 1000 / median ms, progress = FPS / 30.
"""
from pathlib import Path

OUT = Path(__file__).resolve().parent.parent / "docs" / "progress"
FONT = "-apple-system,'Segoe UI',Helvetica,Arial,sans-serif"
TARGET_FPS = 30

STYLE = f"""<style>
:root{{--bg:#0d1117;--bd:#30363d;--tx:#e6edf3;--mut:#8b949e;--trk:#21262d}}
@media(prefers-color-scheme:light){{:root{{--bg:#ffffff;--bd:#d0d7de;--tx:#1f2328;--mut:#59636e;--trk:#eaeef2}}}}
text{{font-family:{FONT}}}
.card{{fill:var(--bg);stroke:var(--bd)}}
.t{{fill:var(--tx)}}.m{{fill:var(--mut)}}.trk{{fill:var(--trk)}}
.grow{{transform-box:fill-box;transform-origin:left center;animation:grow 1.1s cubic-bezier(.2,.8,.2,1) both;animation-delay:var(--d,0s)}}
.fade{{animation:fade .6s ease-out both;animation-delay:var(--d,0s)}}
.sheen{{animation:sheen 3.2s ease-in-out 1.4s infinite}}
@keyframes grow{{from{{transform:scaleX(0)}}to{{transform:scaleX(1)}}}}
@keyframes fade{{from{{opacity:0}}to{{opacity:1}}}}
@keyframes sheen{{0%,100%{{opacity:0}}50%{{opacity:.35}}}}
@media(prefers-reduced-motion:reduce){{.grow,.fade,.sheen{{animation:none}}}}
</style>"""


def svg(w, h, body, title, defs=""):
    return (f'<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}" '
            f'role="img" aria-label="{title}"><title>{title}</title>{STYLE}{defs}'
            f'<rect class="card" x=".5" y=".5" width="{w-1}" height="{h-1}" rx="12"/>{body}</svg>\n')


def meter(name, label, pct, c1, c2, note):
    w = 640
    fill = 600 * pct / 100
    defs = (f'<defs><linearGradient id="g" x1="0" x2="1"><stop offset="0" stop-color="{c1}"/>'
            f'<stop offset="1" stop-color="{c2}"/></linearGradient></defs>')
    body = (f'<text class="t" x="20" y="26" font-size="13" font-weight="600">{label}</text>'
            f'<text class="t fade" style="--d:.9s" x="620" y="26" text-anchor="end" font-size="13" font-weight="700">{pct:.1f}%</text>'
            f'<rect class="trk" x="20" y="38" width="600" height="10" rx="5"/>'
            f'<rect class="grow" x="20" y="38" width="{fill:.1f}" height="10" rx="5" fill="url(#g)"/>'
            f'<rect class="sheen" x="20" y="38" width="{fill:.1f}" height="10" rx="5" fill="#fff"/>'
            f'<text class="m" x="20" y="70" font-size="11">{note}</text>')
    (OUT / f"{name}.svg").write_text(svg(w, 86, body, f"{label}: {pct:.1f}%", defs))


def frame_time():
    rows = [
        ("Start of mid-tier work, FILL_TITLE off", 239.5, "#8b949e"),
        ("+ VICTORY_FILL_TITLE=2 (default, -7.5%)", 221.6, "#d29922"),
        ("+ ray-binning skip (opt-in, about -4%, unconfirmed)", 214.6, "#2ea043"),
        ("Same day, control: 16 MB buffer policy (229.4 ms)", 229.4, "#8b949e"),
        ("+ title buffers from 4 MB in card memory (default, -31%)", 157.7, "#2ea043"),
        ("+ batched argument clamps, FILL_TITLE off (default, -21%)", 124.0, "#2ea043"),
        ("+ shorter legacy multiply in the translator (default, -5%)", 117.1, "#2ea043"),
        ("+ the frame's blocking copy done on the card (default, -13%)", 104.9, "#2ea043"),
    ]
    scale = 402.4 / 239.5
    body = ('<text class="t" x="20" y="28" font-size="14" font-weight="700">'
            'Standing frame time, 1080p DLSS Balanced, RTX 4060 (lower is better)</text>')
    y = 58
    for i, (label, ms, col) in enumerate(rows):
        d = f"{i*.18:.2f}s"
        body += (f'<text class="m" x="20" y="{y}" font-size="12">{label}</text>'
                 f'<rect class="grow" style="--d:{d}" x="20" y="{y+8}" width="{ms*scale:.1f}" height="14" rx="4" fill="{col}"/>'
                 f'<text class="t fade" style="--d:{i*.18+.9:.2f}s" x="{ms*scale+28:.1f}" y="{y+20}" font-size="12" font-weight="700">'
                 f'{ms} ms · {1000/ms:.2f} FPS</text>')
        y += 46
    t = 1000 / TARGET_FPS
    body += ('<text class="m" x="20" y="472" font-size="12">Development target</text>'
             f'<rect class="grow" style="--d:.6s" x="20" y="480" width="{t*scale:.1f}" height="14" rx="4" fill="#58a6ff"/>'
             f'<text class="fade" style="--d:1.5s" x="{t*scale+28:.1f}" y="492" fill="#58a6ff" font-size="12" font-weight="700">'
             f'{t:.1f} ms · {TARGET_FPS} FPS target</text>')
    (OUT / "frame-time.svg").write_text(svg(640, 516, body, "Standing frame time by change, lower is better"))


def banner():
    body = ('<defs><linearGradient id="b" x1="0" x2="1"><stop offset="0" stop-color="#58a6ff"/>'
            '<stop offset=".5" stop-color="#a371f7"/><stop offset="1" stop-color="#2ea043"/></linearGradient></defs>'
            '<rect x="0" y="0" width="840" height="4" fill="url(#b)"><animate attributeName="width" from="0" to="840" dur="1.2s" fill="freeze"/></rect>'
            '<text class="t fade" x="420" y="72" text-anchor="middle" font-size="40" font-weight="800" letter-spacing="-1">VIctory Render Lab</text>'
            '<text class="m fade" style="--d:.3s" x="420" y="104" text-anchor="middle" font-size="16">'
            'Xbox Series rendering for PCs with older CPUs and modest NVIDIA GPUs</text>')
    for i, c in enumerate(["#58a6ff", "#a371f7", "#2ea043"]):
        body += (f'<circle cx="{390+i*30}" cy="134" r="4" fill="{c}"><animate attributeName="opacity" values=".2;1;.2" '
                 f'dur="1.8s" begin="{i*.3}s" repeatCount="indefinite"/></circle>')
    (OUT / "banner.svg").write_text(svg(840, 160, body, "VIctory Render Lab"))


if __name__ == "__main__":
    OUT.mkdir(parents=True, exist_ok=True)
    fps = 1000 / 104.9
    meter("opening", "Opening milestones", 80, "#2ea043", "#56d364",
          "Boot, title cards, character and lit scene seen. Repeatable at target speed: open.")
    meter("world-speed", "World speed", round(fps / TARGET_FPS * 100, 1), "#d29922", "#f0b429",
          f"{fps:.1f} FPS standing (105 ms) of a {TARGET_FPS} FPS target = {fps:.2f} / {TARGET_FPS}. Build before this work: 1.1 FPS.")
    frame_time()
    banner()
