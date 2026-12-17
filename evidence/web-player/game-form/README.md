# Three game requests, planned and built from scratch (IC-1011), 2026-12-17

The local engine (`krate plan` then `krate create`, as Studio runs them: the
plan's shape seeds the starter and the agreed plan rides on the request),
with `--agent codex` on this Mac -- the Claude Code sign-in had expired.

| Request | Plan's first point | Shape | Build | Result |
|---|---|---|---|---|
| a roblox style granny game | 3D, first person, blocky low-poly, dark | krate-hollow | 125 s, exit 0 | first-person house, the chaser hunts (`granny-chased-in-tab.jpg`); quick: keys:3, playable:yes, 56 fps headless |
| a flappy bird style game | 2D, side-on | krate-bounce | 557 s, exit 0 | 2D canvas2d, flaps in a tab (`flappy-played-in-tab.jpg`) |
| a minecraft style game | 3D, first person, blocky voxel world | krate-hollow | 647 s, exit 0 | voxel world, but `let _ = events::wait(..)` ate every click and key: K-1416 |
| a minecraft style game, after K-1416's pack fix | 3D, first person, blocky voxel world | krate-hollow | 641 s, exit 0 | Space starts it, a click takes Pointer Lock, walks and looks in a tab (`minecraft-played-in-tab.jpg`); quick: mined:1 placed:1 saved:yes playable:yes |

Before the change the same three plans all answered `"shape":"krate-bounce"`
(K-1412).
