# Themes

Press `,`, then select **Display → Theme**. Left and right preview the next theme
immediately and save the choice. Demo changes last only for that demo session.

| Label | `colors` value | Appearance |
| --- | --- | --- |
| LastWave | `lastwave` | Ink surfaces and a sea-glass accent |
| Pure black | `black` | Black background and restrained contrast |
| Daylight | `light` | Light surfaces with dark text |
| Ocean | `ocean` | Navy surfaces and cool blue accent |
| Ember | `ember` | Warm dark surfaces and amber accent |
| Orchid | `orchid` | Dark violet surfaces and purple accent |

Omit `colors` for Auto, which follows an Omarchy theme where available and falls back
to LastWave. `colors = "terminal"` uses colors reported by the terminal. The Accent setting
can follow the playing cover, use the theme's accent, or choose a fixed color.

Put `theme.toml` next to `config.toml` to override any theme colors:

```toml
bg = "#081422"
surface = "#0d1c2e"
player = "#0b192a"
raised = "#172b40"
text = "#ecf3f8"
muted = "#90a9bb"
accent = "#6ec0ee"
```

Supported keys are `bg`, `surface`, `player`, `raised`, `text`, `muted`, `faint`, `danger`,
`unfocused`, `disabled`, `placeholder`, `thumb`, `lyric_near`, `lyric_far`, `highlight`
and `accent`. Colors use six-digit RGB hex strings. Missing or invalid entries retain
the base palette. The app checks for file changes about once per second.

Set `icons = "text"` for any font and `images = "blocks"` for artwork without an image
protocol. Set `power_saving = "on"` to stop animations and reduce redraws. See
[CONFIGURATION.md](CONFIGURATION.md) for paths and a complete example.
