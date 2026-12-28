# Boards

`src/board.cpp` finds the board by its touch chip, `src/display.cpp` drives it.

| Touch | Backlight | Boards | Tested |
|---|---|---|---|
| XPT2046 on pins 25/32/39 | 21 | 2432S028R (2.8") | ILI9341 and ST7789 versions |
| XPT2046 on the display bus | 27 | 2432S024R, 2432S032R, 3248S035R | 2432S024R (ST7789), 3248S035R (ST7796) |
| GT911 or CST816/820 on I2C 33/32 | 27 | 2432S024C, 2432S032C, 3248S035C, JC2432W328C | no |

Controllers: ILI9341, ST7789, ST7796. ESP32-S3 and parallel-bus boards are not supported.
