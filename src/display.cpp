// Copyright (C) 2026 RayvenClaw. Additional permission: see LICENSE-EXCEPTION.
// SPDX-License-Identifier: GPL-3.0-only WITH AdditionRef-CYD-M-exception
#include "display.h"

#define LGFX_USE_V1
#include <LovyanGFX.hpp>
#include <Preferences.h>
#include "board.h"

namespace display {
using board::Controller;
constexpr int BOOT_BUTTON = 0;

// Stored in NVS as one byte; append only.
struct Panel {
  Controller controller;
  bool invert, swapRedBlue;
  uint8_t pack() const { return (uint8_t)controller | invert << 4 | swapRedBlue << 5; }
  static Panel unpack(uint8_t v) { return {(Controller)(v & 15), (bool)(v >> 4 & 1), (bool)(v >> 5 & 1)}; }
};

class Lcd : public lgfx::LGFX_Device {
  lgfx::Bus_SPI bus;
  lgfx::Light_PWM light;
  lgfx::ITouch* touch = nullptr;
  std::unique_ptr<lgfx::Panel_LCD> panel;

  void makeTouch(const board::Info& b) {
    if (b.touch == board::Touch::XPT_OWN_BUS || b.touch == board::Touch::XPT_SHARED_BUS) {
      bool own = b.touch == board::Touch::XPT_OWN_BUS;
      auto t = new lgfx::Touch_XPT2046;
      auto c = t->config();
      c.x_min = 300, c.x_max = 3900, c.y_min = 3700, c.y_max = 200;
      c.pin_int = -1;
      c.bus_shared = !own;
      c.spi_host = own ? -1 : HSPI_HOST;  // -1 = bit-banged
      c.pin_sclk = own ? 25 : 14, c.pin_mosi = own ? 32 : 13, c.pin_miso = own ? 39 : 12, c.pin_cs = 33;
      if (!own) c.freq = 1000000;
      t->config(c);
      touch = t;
    } else if (b.touch != board::Touch::NONE) {
      if (b.touch == board::Touch::GT911) touch = new lgfx::Touch_GT911;
      else touch = new lgfx::Touch_CST816S;
      auto c = touch->config();
      c.i2c_port = 0;
      c.i2c_addr = b.touchAddress;
      c.pin_sda = 33, c.pin_scl = 32, c.pin_rst = 25, c.pin_int = -1;
      c.freq = 400000;
      touch->config(c);
    }
  }

 public:
  void use(const board::Info& b, Panel p) {
    if (!touch) makeTouch(b);
    auto bc = bus.config();
    bc.spi_host = HSPI_HOST;
    bc.freq_write = 40000000;
    bc.dma_channel = SPI_DMA_CH_AUTO;
    bc.pin_sclk = 14, bc.pin_mosi = 13, bc.pin_miso = 12, bc.pin_dc = 2;
    bus.config(bc);
    auto lc = light.config();
    lc.pin_bl = b.backlight, lc.pwm_channel = 7;
    light.config(lc);

    std::unique_ptr<lgfx::Panel_LCD> next;
    if (p.controller == Controller::ST7796) next.reset(new lgfx::Panel_ST7796);
    else if (p.controller == Controller::ST7789) next.reset(new lgfx::Panel_ST7789);
    else next.reset(new lgfx::Panel_ILI9341);
    auto c = next->config();
    c.pin_cs = 15, c.pin_rst = -1, c.pin_busy = -1;
    c.readable = false;
    c.invert = p.invert;
    c.rgb_order = p.swapRedBlue;
    c.offset_rotation = p.controller == Controller::ILI9341 ? 2 : 0;
    c.bus_shared = b.touch == board::Touch::XPT_SHARED_BUS;
    next->config(c);
    next->setBus(&bus);
    next->setLight(&light);
    if (touch) {
      auto tc = touch->config();
      if (b.touch == board::Touch::GT911 || b.touch == board::Touch::CST816) tc.x_max = c.panel_width - 1, tc.y_max = c.panel_height - 1;
      else tc.offset_rotation = p.controller == Controller::ST7789 ? 2 : 0;
      touch->config(tc);
      next->setTouch(touch);
    }
    setPanel(next.get());
    panel = std::move(next);
    init();
    setRotation(1);
    setBrightness(200);
  }
};

static Lcd tft;
static String about;
static lv_display_t* disp;
static const std::function<void(const uint8_t*, size_t)>* sink;
static int tapX, tapY;
static uint32_t tapUntil;
static int brightness = 200;
static bool dimmed, swallow;
static uint32_t frames;

int width() { return tft.width(); }
int height() { return tft.height(); }
uint32_t frame() { return frames; }
const String& description() { return about; }

static bool confirmed() {
  uint16_t x, y;
  return digitalRead(BOOT_BUTTON) == LOW || tft.getTouchRaw(&x, &y);
}

// These panels do not identify themselves, so the person in front of it decides.
static Panel ask(const board::Info& b) {
  // Likely ones first. The 2.8 inch board with the separate touch bus never has the 480x320 controller.
  std::vector<Controller> controllers = {Controller::ILI9341, Controller::ST7789};
  if (b.touch != board::Touch::XPT_OWN_BUS) controllers = {Controller::ST7789, Controller::ILI9341, Controller::ST7796};
  std::vector<Panel> list;
  for (bool swapped : {false, true})
    for (bool invert : {false, true})
      for (Controller c : controllers) list.push_back({c, invert, swapped});
  logLine("The panel cannot be identified. Showing test pictures until the display is tapped or BOOT is pressed");
  for (size_t i = 0;; i = (i + 1) % list.size()) {
    tft.use(b, list[i]);
    int w = tft.width(), h = tft.height();
    tft.fillScreen(TFT_BLACK);
    tft.drawRect(0, 0, w, h, TFT_WHITE);
    tft.setTextColor(TFT_WHITE);
    tft.setTextDatum(textdatum_t::top_center);
    tft.drawString("Does this look right?", w / 2, 20, &fonts::Font2);
    tft.drawString("White on black, a full frame,", w / 2, 54, &fonts::Font2);
    tft.drawString("and colours that match their names", w / 2, 76, &fonts::Font2);
    const struct { const char* n; uint32_t c; } colors[] = {{"RED", 0xFF0000u}, {"GREEN", 0x00C000u}, {"BLUE", 0x0000FFu}};
    for (int k = 0; k < 3; k++) {
      int bw = (w - 40) / 3, x = 10 + k * (bw + 10);
      tft.fillRect(x, 108, bw, 50, colors[k].c);
      tft.drawString(colors[k].n, x + bw / 2, 125, &fonts::Font2);
    }
    tft.drawString("Yes: tap the screen now", w / 2, 178, &fonts::Font2);
    tft.drawString("No: wait, " + String(i + 1) + " of " + String(list.size()), w / 2, 208, &fonts::Font2);
    logLine("Test picture %u: %s%s%s", (unsigned)i + 1, board::name(list[i].controller), list[i].invert ? ", inverted" : "", list[i].swapRedBlue ? ", red/blue swapped" : "");
    // A tap meant for the previous picture must not count for this one.
    uint32_t start = millis();
    while (millis() - start < 700 || (confirmed() && millis() - start < 3000)) delay(20);
    while (millis() - start < 6000) {
      if (confirmed()) {
        while (confirmed()) delay(20);
        return list[i];
      }
      delay(20);
    }
  }
}

static void flush(lv_display_t* d, const lv_area_t* a, uint8_t* px) {
  int w = lv_area_get_width(a), h = lv_area_get_height(a);
  if (sink) (*sink)(px, w * h * 2);
  else frames++;
  lv_draw_sw_rgb565_swap(px, w * h);  // the byte order of the panel, so LovyanGFX sends it without a copy
  // LVGL draws the next part in the other buffer while this one is being sent.
  static bool open;
  if (!open) tft.startWrite();
  tft.waitDMA();
  tft.pushImageDMA(a->x1, a->y1, w, h, (lgfx::swap565_t*)px);
  open = !lv_display_flush_is_last(d);
  if (!open) tft.endWrite();
  lv_display_flush_ready(d);
}

static void readTouch(lv_indev_t*, lv_indev_data_t* data) {
  static int lastX, lastY;
  uint16_t x, y;
  if ((int32_t)(tapUntil - millis()) > 0) {
    lastX = tapX, lastY = tapY;
    data->state = LV_INDEV_STATE_PRESSED;
  } else if (tft.getTouch(&x, &y)) {
    lastX = x, lastY = y;
    data->state = LV_INDEV_STATE_PRESSED;
  } else {
    data->state = LV_INDEV_STATE_RELEASED;
    swallow = false;
  }
  // The touch that wakes the display must not also press what is under it.
  if (dimmed && data->state == LV_INDEV_STATE_PRESSED) {
    dimmed = false, swallow = true;
    tft.setBrightness(brightness);
    lv_display_trigger_activity(disp);
  }
  if (swallow) data->state = LV_INDEV_STATE_RELEASED;
  data->point.x = constrain(lastX, 0, width() - 1);
  data->point.y = constrain(lastY, 0, height() - 1);
}

void begin() {
  pinMode(BOOT_BUTTON, INPUT_PULLUP);
  board::Info b = board::detect();
  logLine("Panel identifies as %s (%s)", board::name(b.controller), b.registers.c_str());
  Preferences p;
  p.begin("cydm", true);
  int stored = p.isKey("panel") ? p.getUChar("panel") : -1;
  uint16_t cal[8];
  bool calibrated = p.isKey("cal") && p.getBytes("cal", cal, sizeof cal) == sizeof cal;
  p.end();

  Panel panel = {b.controller, false, false};
  bool asked = false;
  if (stored >= 0) {
    panel = Panel::unpack(stored);
    tft.use(b, panel);
  } else if (b.controller != Controller::UNKNOWN) {
    tft.use(b, panel);
  } else {
    panel = ask(b);
    asked = true;
    p.begin("cydm", false);
    p.putUChar("panel", panel.pack());
    p.end();
  }
  about = String(board::name(panel.controller)) + (panel.invert ? " inverted" : "") + ", " + board::name(b.touch) + (stored >= 0 || asked ? ", chosen by hand" : ", read from the panel");
  logLine("Display %dx%d: %s", width(), height(), about.c_str());
  if (calibrated) tft.setTouchCalibrate(cal);

  frames = esp_random() | 1;  // a picture kept from before a restart must not look current
  lv_init();
  lv_tick_set_cb([]() -> uint32_t { return millis(); });
  size_t size = width() * 8 * 2;  // LVGL goes through all widgets for every part. A full redraw takes 48 ms with 12 lines, 59 with 8, 90 with 4
  void *a = heap_caps_malloc(size, MALLOC_CAP_DMA), *z = heap_caps_malloc(size, MALLOC_CAP_DMA);
  disp = lv_display_create(width(), height());
  lv_display_set_buffers(disp, a, z, size, LV_DISPLAY_RENDER_MODE_PARTIAL);
  lv_display_set_flush_cb(disp, flush);
  lv_indev_t* in = lv_indev_create();
  lv_indev_set_type(in, LV_INDEV_TYPE_POINTER);
  lv_indev_set_read_cb(in, readTouch);
  // The default touch mapping was measured on the 2.8 inch board with the separate touch bus.
  if ((asked && b.touch != board::Touch::NONE) || (b.touch == board::Touch::XPT_SHARED_BUS && !calibrated)) calibrate();
}

void setBrightness(int v) {
  brightness = constrain(v, 5, 255);
  dimmed = false;
  tft.setBrightness(brightness);
}

void idle(int minutes) {
  if (dimmed || !minutes || lv_display_get_inactive_time(disp) < minutes * 60000u) return;
  dimmed = true;
  tft.setBrightness(min(brightness, 4));
}

void setFlip(bool flip) {
  tft.setRotation(flip ? 3 : 1);
  lv_obj_invalidate(lv_screen_active());
}

void setInvert(bool invert) { tft.invertDisplay(invert); }

void calibrate() {
  Unwatched pause;
  uint16_t cal[8];
  tft.fillScreen(TFT_BLACK);
  tft.setTextDatum(textdatum_t::middle_center);
  tft.setTextColor(TFT_WHITE);
  tft.drawString("Tap the arrow in each corner", width() / 2, height() / 2, &fonts::Font2);
  tft.calibrateTouch(cal, TFT_YELLOW, TFT_BLACK, 20);
  Preferences p;
  p.begin("cydm", false);
  p.putBytes("cal", cal, sizeof cal);
  p.end();
  lv_obj_invalidate(lv_screen_active());
}

void forgetPanel() {
  Preferences p;
  p.begin("cydm", false);
  p.remove("panel");
  p.remove("cal");
  p.end();
}

void tap(int x, int y) {
  tapX = x, tapY = y;
  tapUntil = millis() + 100;
}

// Drawing needs 6 KB of stack. A task of its own has that only while it lasts; the caller, who owns the connection,
// sends each part.
void capture(const std::function<void(const uint8_t*, size_t)>& send) {
  static struct { const uint8_t* px; size_t n; TaskHandle_t caller, painter; } part;
  part = {nullptr, 0, xTaskGetCurrentTaskHandle(), nullptr};
  auto paint = [](void*) {
    static const std::function<void(const uint8_t*, size_t)> pass = [](const uint8_t* px, size_t n) {
      part.px = px, part.n = n;
      xTaskNotifyGive(part.caller);
      ulTaskNotifyTake(pdTRUE, portMAX_DELAY);
    };
    part.painter = xTaskGetCurrentTaskHandle();
    lv_refr_now(disp);
    sink = &pass;
    lv_obj_invalidate(lv_screen_active());
    lv_refr_now(disp);
    sink = nullptr;
    part.px = nullptr;
    xTaskNotifyGive(part.caller);
    vTaskDelete(nullptr);
  };
  if (xTaskCreatePinnedToCore(paint, "capture", 8192, nullptr, 1, nullptr, 1) != pdPASS) return;
  while (ulTaskNotifyTake(pdTRUE, portMAX_DELAY), part.px) {
    send(part.px, part.n);
    xTaskNotifyGive(part.painter);
  }
}
}
