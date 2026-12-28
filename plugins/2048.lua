-- Copyright (C) 2026 RayvenClaw. Additional permission: see LICENSE-EXCEPTION.
-- SPDX-License-Identifier: GPL-3.0-only WITH AdditionRef-CYD-M-exception
local COLORS = { [0] = 0x18202A, [2] = 0x2E3B4A, [4] = 0x3A4D63, [8] = 0x8A4B00, [16] = 0x9A4412, [32] = 0xA33B24,
  [64] = 0xB02E2E, [128] = 0x7A5C00, [256] = 0x6B6400, [512] = 0x4B6B1E, [1024] = 0x1F6F54, [2048] = 0x1D5FA8 }

-- Cell k of line i, counted from the edge the tiles move towards.
local LINES = {
  left = function(i, k) return (i - 1) * 4 + k end,
  right = function(i, k) return i * 4 + 1 - k end,
  up = function(i, k) return (k - 1) * 4 + i end,
  down = function(i, k) return (4 - k) * 4 + i end,
}

local function start()
  local cells, board, score = {}, {}, 0
  for i = 1, 16 do
    cells[i] = ui.button { x = 6 + (i - 1) % 4 * 50, y = 6 + (i - 1) // 4 * 50, w = 47, h = 47, text = "" }
  end
  local info = ui.label { x = 212, y = 4, w = ui.width - 218, size = 20, align = "center", text = "0" }

  local function draw()
    for i, c in ipairs(cells) do
      c:set { text = board[i] > 0 and board[i] or "", color = COLORS[board[i]] or 0x6A3FA0 }
    end
    info:set { text = score }
  end

  local function spawn()
    local empty = {}
    for i = 1, 16 do if board[i] == 0 then empty[#empty + 1] = i end end
    board[empty[math.random(#empty)]] = math.random(10) == 10 and 4 or 2
  end

  -- Returns the board after the move, the points, and whether anything moved.
  local function slide(at)
    local new, points, moved = {}, 0, false
    for i = 1, 4 do
      local out, open = {}, false
      for k = 1, 4 do
        local v = board[at(i, k)]
        if v > 0 and open and out[#out] == v then
          out[#out], open, points = v * 2, false, points + v * 2
        elseif v > 0 then
          out[#out + 1], open = v, true
        end
      end
      for k = 1, 4 do
        local c = at(i, k)
        new[c] = out[k] or 0
        moved = moved or new[c] ~= board[c]
      end
    end
    return new, points, moved
  end

  local function move(at)
    local new, points, moved = slide(at)
    if not moved then return end
    board, score = new, score + points
    spawn()
    draw()
    for _, line in pairs(LINES) do
      local _, _, possible = slide(line)
      if possible then return end
    end
    ui.toast("Game over with " .. score .. " points")
  end

  local function reset()
    for i = 1, 16 do board[i] = 0 end
    score = 0
    spawn()
    spawn()
    draw()
  end

  local function arrow(x, y, icon, line)
    ui.button { x = x, y = y, w = 46, h = 44, text = icon, on_click = function() move(line) end }
  end
  arrow(241, 30, "\u{F077}", LINES.up)
  arrow(214, 77, "\u{F053}", LINES.left)
  arrow(268, 77, "\u{F054}", LINES.right)
  arrow(241, 124, "\u{F078}", LINES.down)
  ui.button { x = 214, y = 172, w = 100, h = 34, text = "New game", on_click = reset }
  reset()
end

return { name = "2048", version = "1.0", description = "Slide and merge the tiles with the arrow buttons", start = start }
