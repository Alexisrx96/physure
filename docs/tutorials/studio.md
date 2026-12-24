# Physure Visual Studio Guide

## Usage
1. Click **Studio** in the report navigation bar to open the non-printing workspace dialog (press `Escape` or **Close** to exit).
2. Select any report curve (`svg.curve[data-points]`) in either pane without modifying original figures.
3. **Layout & Docking**: Switch between **Floating**, **Dock Bottom**, and **Dock Right**; toggle **Split: H / V**; drag the divider to resize panes; click **Swap** to exchange panes.
4. **Navigation**: Use mouse wheel or `+`/`−` to zoom, drag to pan, and **Reset** to restore bounds and clear overlays.
5. **Analysis**:
   - **Link: On** synchronizes crosshairs and X-axis zoom/pan when both panes share the same X unit.
   - Switch mode to **Add Marker** to place vertical reference lines, or **Measure** to drag an interval and read `Δx`, `Δy`, and slope.
   - Choose **Colorblind (Okabe-Ito)** or **High Contrast** palettes as needed.
6. **Playback & Export**: Click **Play** (with `0.5x`–`4x` speed) to sweep the cursor, **PNG** to save the current dual-pane frame, or **Rec WebM** to record a synchronized WebM animation.

## Limits
- Parses up to `50,000` points per curve and subsamples large visible ranges using min-max bins to preserve peaks and valleys.
- WebM recording requires browser `MediaRecorder` support and is capped at `15` seconds per clip.
- Offline only: no network calls, no `innerHTML`, and original SVG elements remain untouched.
