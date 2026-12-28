/* Copyright (C) 2026 RayvenClaw. Additional permission: see LICENSE-EXCEPTION.
 * SPDX-License-Identifier: GPL-3.0-only WITH AdditionRef-CYD-M-exception */
/* The parts of LVGL a redraw spends its time in, moved from flash to instruction memory that is otherwise unused.
   Free after this: about 19 KB. If the linker reports that iram0_0_seg is full, take a line out. */
SECTIONS
{
  .iram0.lvgl : ALIGN(4)
  {
    *lv_draw_sw_blend_to_rgb565.c.o(.literal.lv_draw_sw_blend_color_to_rgb565 .text.lv_draw_sw_blend_color_to_rgb565)
    *lv_font_fmt_txt.c.o(.literal .literal.* .text .text.*)
    *lv_font.c.o(.literal .literal.* .text .text.*)
    *lv_draw.c.o(.literal .literal.* .text .text.*)
    *lv_draw_buf.c.o(.literal .literal.* .text .text.*)
    *lv_draw_utils.c.o(.literal .literal.* .text .text.*)
    *lv_draw_label.c.o(.literal .literal.* .text .text.*)
    *lv_draw_rect.c.o(.literal .literal.* .text .text.*)
    *lv_draw_sw_letter.c.o(.literal .literal.* .text .text.*)
    *lv_draw_sw_blend.c.o(.literal .literal.* .text .text.*)
    *lv_draw_sw_fill.c.o(.literal .literal.* .text .text.*)
    *lv_event.c.o(.literal .literal.* .text .text.*)
    *lv_obj_event.c.o(.literal .literal.* .text .text.*)
    *lv_style.c.o(.literal .literal.* .text .text.*)
    *lv_obj_style.c.o(.literal.*get_* .text.*get_* .literal.*has_* .text.*has_*)
    *lv_area.c.o(.literal.lv_area_* .text.lv_area_*)
    . = ALIGN(4);
  } > iram0_0_seg
}
INSERT AFTER .iram0.text;
