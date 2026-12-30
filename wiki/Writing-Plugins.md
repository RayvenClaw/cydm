One `.lua` file (Lua 5.4; 32 KB at most, 128 KB with an SD card) that returns a table. The file name is the plugin's ID.

"New plugin", and "Edit" in the menu of a plugin, open an editor in the web GUI. "Save and show" puts the plugin on the screen at once:

![Editor for a plugin in the web GUI](https://raw.githubusercontent.com/RayvenClaw/cydm/main/wiki/images/web-gui-editor.png)

```lua
return {
  name = "Hello", version = "1.0", description = "Shown in the web GUI",
  settings = {                      -- becomes a form; types: text, lines, number, bool, secret
    { key = "who", label = "Name", type = "text", default = "world" },
  },
  start = function(cfg)
    local l = ui.label { x = 12, y = 12, size = 28, text = "Hello " .. cfg.who }
    timer.every(1000, function() l:set { text = os.date("%H:%M:%S") } end)
  end,
}
```

| Call | Notes |
|---|---|
| `ui.label{text,size,align,color}` | Sizes 14, 20, 28, 48 (48 is ASCII only) |
| `ui.button{text,on_click}` | |
| `ui.tile{title,value,active,on_click}` | |
| `ui.switch{value,on_change}`, `ui.slider{min,max,value,on_change}` | A slider reports on release |
| `ui.bar{min,max,value}`, `ui.gauge{min,max,value}` | |
| `ui.chart{points,min,max}` | `chart:push(v)`; `nil` leaves a gap |
| `ui.grid{cols,row_h}` | Pass `parent = grid` to other widgets |
| `ui.clear()`, `ui.toast(text)`, `ui.width`, `ui.height` | |
| `timer.every(ms, fn)`, `timer.after(ms, fn)` | `t:stop()` |
| `timer.ms()` | Milliseconds since the start, to measure how long something takes; `nil` instead of a function in firmware up to 1.6 |
| `http.get(url, opts, fn)`, `http.post(url, opts, fn)` | `opts = {headers, body, ca}`; `ca` = PEM certificate to trust instead of the public ones, host name not checked; `fn(status, body)`, status 0 = failed; 24 KB and 30 s at most |
| `ping(host, fn)` | `fn(ms)`, `nil` = lost |
| `tcp.connect(host, port, {on_open, on_line, on_close})` | One connection per plugin; `on_line(text)` up to 8 KB, `on_close(why)`; `tcp.send(s)`, `tcp.close()` |
| `sha256(s)` | 32 bytes, not hex |
| `miner.start(header, difficulty, fn)` | 80-byte block header; `fn(nonce, difficulty)` per share; `miner.stop()`, `miner.stats()` = thousand hashes, best difficulty |
| `json.encode(t)`, `json.decode(s)`, `log(...)`, `wifi.connected()`, `wifi.ip()` | |

- Every widget takes `x, y, w, h, color, hidden, parent`; change it later with `w:set{...}`.
- Colours: `0xRRGGBB` or `ink muted accent tile good warn bad background`.
- Limits: 80 KB of memory, less if the display itself would run short, 3 s per callback. A plugin that exceeds them or raises an error is stopped, the message shown, and started again after 1 minute, then 2, 4, up to 60.
- Only the plugin on screen runs.
- `https://` needs 64 KB of free memory while connecting; with less, the request fails with status 0 and "Not enough memory for https".

Upload from a shell:

```sh
curl -u admin:PASSWORD -H 'X-CYDM: 1' --data-binary @hello.lua 'http://IP/api/plugin?id=hello'
```

Over 32 KB: send parts of at most 32 KB in order with `&at=OFFSET`, then an empty POST with `&size=TOTAL`.
