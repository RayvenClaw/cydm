// Copyright (C) 2026 RayvenClaw. Additional permission: see LICENSE-EXCEPTION.
// SPDX-License-Identifier: GPL-3.0-only WITH AdditionRef-CYD-M-exception
#include "shell.h"

#include <ESPmDNS.h>
#include <Preferences.h>
#include <WiFi.h>
#include <time.h>
#include <algorithm>
#include "display.h"
#include "hub.h"
#include "plugins.h"
#include "storage.h"

LV_FONT_DECLARE(text_14)
LV_FONT_DECLARE(text_20)
LV_FONT_DECLARE(text_28)
LV_FONT_DECLARE(big_48)

namespace shell {
static lv_obj_t *bar, *titleLabel, *wifiLabel, *clockLabel, *content, *toastBox;
static uint32_t toastUntil;

enum View { OTHER, SCANNING, NETWORKS };
static View view;
static bool onWifi;
static lv_obj_t* wifiInfo;
static String savedSsid, savedPass, trySsid, tryPass;
static uint32_t tryStart, lastRetry, scanAt;
static volatile uint8_t lostReason;
static bool online, wantCalibration;

// Pages replace the widget whose event asked for them, so they open from loop().
static void (*next)();

const lv_font_t* font(int size) {
  return size >= 48 ? &big_48 : size >= 28 ? &text_28 : size >= 20 ? &text_20 : &text_14;
}

static lv_obj_t* label(lv_obj_t* parent, const char* text, int size = 14, uint32_t color = INK) {
  lv_obj_t* l = lv_label_create(parent);
  lv_label_set_text(l, text);
  lv_obj_set_style_text_font(l, font(size), 0);
  lv_obj_set_style_text_color(l, lv_color_hex(color), 0);
  return l;
}

void setText(lv_obj_t* label, const char* text) {
  if (strcmp(text, lv_label_get_text(label))) lv_label_set_text(label, text);
}

bool paint(lv_obj_t* o, lv_style_prop_t prop, uint32_t color, lv_style_selector_t part) {
  lv_style_value_t old, v;
  v.color = lv_color_hex(color);
  if (lv_obj_get_local_style_prop(o, prop, &old, part) == LV_STYLE_RES_FOUND && lv_color_eq(old.color, v.color)) return false;
  lv_obj_set_local_style_prop(o, prop, v, part);
  return true;
}

void surface(lv_obj_t* o, uint32_t color) {
  bool fill = paint(o, LV_STYLE_BG_COLOR, color), edge = paint(o, LV_STYLE_BORDER_COLOR, color == TILE ? LINE : color);
  if (!fill && !edge) return;
  lv_obj_set_style_border_width(o, 1, 0);
  lv_obj_set_style_shadow_width(o, 0, 0);
  lv_obj_set_style_radius(o, 10, 0);
}

static lv_obj_t* button(lv_obj_t* parent, const char* text, lv_event_cb_t cb, void* arg = nullptr, bool primary = false) {
  lv_obj_t* b = lv_button_create(parent);
  surface(b, primary ? ACCENT : TILE);
  lv_obj_t* l = label(b, text, 14, primary ? BG : INK);
  lv_label_set_long_mode(l, LV_LABEL_LONG_MODE_DOTS);
  lv_obj_set_style_max_width(l, lv_pct(100), 0);
  lv_obj_set_height(l, lv_font_get_line_height(font(14)));
  lv_obj_center(l);
  lv_obj_add_event_cb(b, cb, LV_EVENT_CLICKED, arg);
  return b;
}

static void ask(const char* title, const String& hint, const String& value, void (*done)(const char*), void (*back)());

static void connectSaved() {
  static int tries;
  lastRetry = millis();
  // A driver that got stuck only recovers when it is started again. Unlike a restart, this keeps the time and the plugin.
  if (++tries % 10 == 0) {
    logLine("Starting Wi-Fi again");
    WiFi.mode(WIFI_OFF);
    WiFi.mode(WIFI_STA);
  }
  if (savedSsid.length()) WiFi.begin(savedSsid.c_str(), savedPass.c_str());
}

lv_obj_t* page(const char* title) {
  if (onWifi && !WiFi.isConnected() && !trySsid.length()) connectSaved();
  view = OTHER;
  onWifi = false;
  wifiInfo = nullptr;
  lv_label_set_text(titleLabel, title);
  lv_obj_clean(content);
  lv_obj_set_layout(content, LV_LAYOUT_NONE);
  lv_obj_set_style_pad_all(content, 0, 0);
  lv_obj_scroll_to(content, 0, 0, LV_ANIM_OFF);
  return content;
}

static lv_obj_t* column(const char* title) {
  lv_obj_t* c = page(title);
  lv_obj_set_flex_flow(c, LV_FLEX_FLOW_COLUMN);
  lv_obj_set_style_pad_all(c, 8, 0);
  lv_obj_set_style_pad_row(c, 6, 0);
  return c;
}

void home() {
  lv_obj_t* c = page(device.name.c_str());
  lv_obj_set_flex_flow(c, LV_FLEX_FLOW_ROW_WRAP);
  lv_obj_set_style_pad_all(c, 8, 0);
  lv_obj_set_style_pad_gap(c, 8, 0);
  int cols = display::width() / 150, tile = (display::width() - 8 * (cols + 1)) / cols;
  for (auto& p : plugins::all()) {
    lv_obj_t* b = button(c, p.name.c_str(), [](lv_event_t* e) {
      size_t i = (size_t)lv_event_get_user_data(e);
      if (i < plugins::all().size()) plugins::request(plugins::all()[i].id);
    }, (void*)(&p - plugins::all().data()));
    lv_obj_set_size(b, tile, 58);
  }
  lv_obj_t* s = button(c, LV_SYMBOL_SETTINGS "  Settings", [](lv_event_t*) { next = settings; });
  lv_obj_set_size(s, tile, 58);
}

void settings() {
  lv_obj_t* c = column("Settings");
  if (WiFi.isConnected()) {
    label(c, ("http://" + WiFi.localIP().toString()).c_str(), 20, ACCENT);
    label(c, ("User admin, password " + webPassword()).c_str());
  } else {
    label(c, "Not connected to Wi-Fi", 20);
  }
  lv_obj_set_size(button(c, LV_SYMBOL_WIFI "  Choose Wi-Fi network", [](lv_event_t*) { next = wifi; }, nullptr, !WiFi.isConnected()), lv_pct(100), 42);
  label(c, ("Name: " + device.name).c_str(), 14, MUTED);
  lv_obj_set_size(button(c, "Change name", [](lv_event_t*) {
    ask("Name", "Shown here and in the hub, up to 40 characters", device.name, [](const char* t) {
      String err = setName(t);
      if (err.length()) return toast(err.c_str());
      saveDevice();
      next = settings;
    }, settings);
  }), lv_pct(100), 42);
  label(c, ("Hub: " + hub::status()).c_str(), 14, MUTED);
  lv_obj_set_size(button(c, "Set hub address", [](lv_event_t*) {
    ask("Hub address", "For example 192.168.1.10:8080", hub::url(), [](const char* t) {
      String err = hub::configure(t);
      if (err.length()) return toast(err.c_str());
      next = settings;
    }, settings);
  }), lv_pct(100), 42);
  lv_obj_set_size(button(c, "Rotate by 180 degrees", [](lv_event_t*) {
    device.flip = !device.flip;
    display::setFlip(device.flip);
    saveDevice();
  }), lv_pct(100), 42);
  lv_obj_set_size(button(c, "Calibrate touch", [](lv_event_t*) { requestCalibration(); }), lv_pct(100), 42);
  label(c, "Brightness", 14, MUTED);
  lv_obj_t* s = lv_slider_create(c);
  lv_obj_set_width(s, display::width() - 40);
  lv_obj_set_style_margin_left(s, 10, 0);
  lv_obj_set_style_margin_ver(s, 8, 0);
  lv_slider_set_range(s, 5, 255);
  lv_slider_set_value(s, device.brightness, LV_ANIM_OFF);
  lv_obj_add_event_cb(s, [](lv_event_t* e) {
    device.brightness = lv_slider_get_value((lv_obj_t*)lv_event_get_target(e));
    display::setBrightness(device.brightness);
    if (lv_event_get_code(e) == LV_EVENT_RELEASED) saveDevice();
  }, LV_EVENT_ALL, nullptr);
  if (storage::card()) label(c, ("Plugins are on the SD card, " + String((uint32_t)(storage::cardSize() >> 30)) + " GB").c_str(), 14, MUTED);
  label(c, "CYD-M " CYDM_VERSION, 14, MUTED);
  lv_obj_t* legal = label(c, "Copyright (C) 2026 RayvenClaw. Free software under the GNU GPL version 3, without any warranty. License and source: github.com/RayvenClaw/cydm", 14, MUTED);
  lv_obj_set_width(legal, lv_pct(100));
  lv_obj_t* d = label(c, display::description().c_str(), 14, MUTED);
  lv_obj_set_width(d, lv_pct(100));
}

void error(const String& name, const String& text, int minutes) {
  lv_obj_t* c = column(name.c_str());
  label(c, "This plugin stopped", 20, BAD);
  lv_obj_t* l = label(c, text.c_str());
  lv_obj_set_width(l, lv_pct(100));
  label(c, ("Starts again by itself in " + String(minutes) + " min").c_str(), 14, MUTED);
  lv_obj_set_size(button(c, "Start again", [](lv_event_t*) { plugins::request(plugins::active()); }), lv_pct(100), 42);
}

void message(const char* text) {
  lv_obj_t* l = label(page("CYD-M"), text, 20);
  lv_obj_set_width(l, display::width() - 24);
  lv_obj_set_pos(l, 12, 20);
}

void installing(int percent) {
  String text = "Installing an update.\nDo not unplug the display.";
  if (percent >= 0) text += "\n\n" + String(percent) + " %";
  message(text.c_str());
  lv_refr_now(nullptr);
}

void toast(const char* text) {
  lv_label_set_text(lv_obj_get_child(toastBox, 0), text);
  lv_obj_set_hidden(toastBox, false);
  toastUntil = millis() + 4000;
}

// ---- Wi-Fi

void wifi() {
  lv_obj_t* c = column("Wi-Fi");
  onWifi = true;
  view = SCANNING;
  scanAt = millis();
  wifiInfo = label(c, "Looking for networks", 20);
  // A station that keeps retrying a missing network never lets a scan run.
  if (!WiFi.isConnected()) WiFi.disconnect();
}

static String pickedSsid, askTitle, askHint, askValue;
static void (*askDone)(const char* text);
static void (*askBack)();

static void askPage() {
  lv_obj_t* c = page(askTitle.c_str());
  onWifi = askBack == wifi;
  lv_obj_t* l = label(c, askHint.c_str(), 14, MUTED);
  lv_obj_set_pos(l, 8, 6);
  lv_obj_t* ta = lv_textarea_create(c);
  lv_textarea_set_one_line(ta, true);
  lv_textarea_set_max_length(ta, 120);
  lv_textarea_set_text(ta, askValue.c_str());
  lv_obj_set_style_text_font(ta, font(14), 0);
  surface(ta, TILE);
  lv_obj_set_pos(ta, 6, 26);
  lv_obj_set_size(ta, display::width() - 12, 38);
  lv_obj_t* kb = lv_keyboard_create(c);
  lv_obj_set_align(kb, LV_ALIGN_TOP_LEFT);
  lv_obj_set_pos(kb, 0, 68);
  lv_obj_set_size(kb, display::width(), display::height() - BAR - 68);
  lv_obj_set_style_bg_color(kb, lv_color_hex(BG), 0);
  lv_obj_set_style_bg_color(kb, lv_color_hex(TILE), LV_PART_ITEMS);
  lv_obj_set_style_bg_color(kb, lv_color_hex(LINE), (int)LV_PART_ITEMS | (int)LV_STATE_CHECKED);
  lv_keyboard_set_textarea(kb, ta);
  lv_obj_add_event_cb(kb, [](lv_event_t* e) { askDone(lv_textarea_get_text(lv_keyboard_get_textarea((lv_obj_t*)lv_event_get_target(e)))); }, LV_EVENT_READY, nullptr);
  lv_obj_add_event_cb(kb, [](lv_event_t*) { next = askBack; }, LV_EVENT_CANCEL, nullptr);
}

static void ask(const char* title, const String& hint, const String& value, void (*done)(const char*), void (*back)()) {
  askTitle = title, askHint = hint, askValue = value, askDone = done, askBack = back;
  next = askPage;
}

static void showNetworks(int n) {
  lv_obj_t* c = column("Wi-Fi");
  onWifi = true;
  view = NETWORKS;
  std::vector<String> seen;
  for (int i = 0; i < n; i++) {
    String ssid = WiFi.SSID(i);
    if (!ssid.length() || std::find(seen.begin(), seen.end(), ssid) != seen.end()) continue;
    seen.push_back(ssid);
    bool open = WiFi.encryptionType(i) == WIFI_AUTH_OPEN;
    int rssi = WiFi.RSSI(i);
    String text = ssid + "   " + (rssi > -60 ? "strong" : rssi > -75 ? "medium" : "weak") + (open ? ", open" : "");
    lv_obj_t* b = button(c, text.c_str(), [](lv_event_t* e) {
      int i = (int)(intptr_t)lv_event_get_user_data(e);
      pickedSsid = WiFi.SSID(i);
      if (WiFi.encryptionType(i) == WIFI_AUTH_OPEN) connect(pickedSsid, "");
      else ask("Wi-Fi password", pickedSsid, "", [](const char* t) { connect(pickedSsid, t); }, wifi);
    }, (void*)(intptr_t)i);
    lv_obj_set_size(b, lv_pct(100), 42);
  }
  if (seen.empty()) label(c, "No networks found", 20);
  lv_obj_set_size(button(c, LV_SYMBOL_REFRESH "  Search again", [](lv_event_t*) { next = wifi; }), lv_pct(100), 42);
}

void connect(const String& ssid, const String& pass) {
  trySsid = ssid, tryPass = pass;
  next = [] {
    message(("Connecting to " + trySsid).c_str());
    WiFi.disconnect();
    lostReason = 0;
    WiFi.begin(trySsid.c_str(), tryPass.c_str());
    tryStart = millis();
  };
}

static void wifiLoop() {
  bool up = WiFi.isConnected();
  if (up && !online) {
    logLine("Connected to %s as %s", WiFi.SSID().c_str(), WiFi.localIP().toString().c_str());
    MDNS.end();
    MDNS.begin(WiFi.getHostname());
    MDNS.addService("http", "tcp", 80);
  }
  if (!up && online) logLine("Wi-Fi lost (reason %u)", lostReason);
  online = up;

  if (trySsid.length() && !next) {
    if (up && WiFi.SSID() == trySsid) {
      savedSsid = trySsid, savedPass = tryPass, trySsid = "";
      Preferences p;
      p.begin("cydm", false);
      p.putString("ssid", savedSsid);
      p.putString("pass", savedPass);
      p.end();
      next = settings;
    } else if (millis() - tryStart > 15000) {
      uint8_t why = lostReason;
      const char* text = why == WIFI_REASON_NO_AP_FOUND ? "Network not found. It may be out of range."
          : why == WIFI_REASON_4WAY_HANDSHAKE_TIMEOUT || why == WIFI_REASON_HANDSHAKE_TIMEOUT || why == WIFI_REASON_AUTH_FAIL || why == WIFI_REASON_AUTH_EXPIRE
              ? "The network refused the password."
              : "Could not connect. Try again.";
      logLine("Could not connect to %s: %s (reason %u)", trySsid.c_str(), text, why);
      trySsid = "";
      toast(text);
      next = wifi;
    }
    return;
  }
  if (view == SCANNING && (int32_t)(millis() - scanAt) >= 0) {
    int n = WiFi.scanComplete();
    if (n >= 0) return showNetworks(n);
    if (n == WIFI_SCAN_FAILED) WiFi.scanNetworks(true);
    scanAt = millis() + 400;
  }
  if (!up && !onWifi && savedSsid.length() && millis() - lastRetry > 30000) connectSaved();
}

bool reachable() { return WiFi.isConnected() || !savedSsid.length(); }
void requestCalibration() { wantCalibration = true; }

void begin() {
  lv_display_t* d = lv_display_get_default();
  lv_display_set_theme(d, lv_theme_default_init(d, lv_color_hex(ACCENT), lv_color_hex(GOOD), true, &text_14));

  lv_obj_t* s = lv_screen_active();
  lv_obj_set_style_bg_color(s, lv_color_hex(BG), 0);
  lv_obj_set_scrollable(s, false);

  bar = lv_obj_create(s);
  lv_obj_remove_style_all(bar);
  lv_obj_set_size(bar, lv_pct(100), BAR);
  lv_obj_set_style_bg_color(bar, lv_color_hex(TOP), 0);
  lv_obj_set_style_bg_opa(bar, LV_OPA_COVER, 0);
  lv_obj_set_style_border_color(bar, lv_color_hex(LINE), 0);
  lv_obj_set_style_border_width(bar, 1, 0);
  lv_obj_set_style_border_side(bar, LV_BORDER_SIDE_BOTTOM, 0);
  // The whole left half goes home: a 28 px icon is a poor target on a resistive panel.
  lv_obj_t* h = lv_obj_create(bar);
  lv_obj_remove_style_all(h);
  lv_obj_set_size(h, 200, BAR);
  lv_obj_add_event_cb(h, [](lv_event_t*) { plugins::request(""); }, LV_EVENT_CLICKED, nullptr);
  lv_obj_align(label(h, LV_SYMBOL_HOME, 14, ACCENT), LV_ALIGN_LEFT_MID, 10, 0);
  titleLabel = label(h, "CYD-M");
  lv_obj_align(titleLabel, LV_ALIGN_LEFT_MID, 36, 0);
  clockLabel = label(bar, "", 14, MUTED);
  lv_obj_align(clockLabel, LV_ALIGN_RIGHT_MID, -10, 0);
  wifiLabel = label(bar, LV_SYMBOL_WIFI, 14, MUTED);
  lv_obj_align(wifiLabel, LV_ALIGN_RIGHT_MID, -60, 0);

  content = lv_obj_create(s);
  lv_obj_remove_style_all(content);
  lv_obj_set_pos(content, 0, BAR);
  lv_obj_set_size(content, display::width(), display::height() - BAR);
  lv_obj_set_scroll_dir(content, LV_DIR_VER);

  toastBox = lv_obj_create(lv_layer_top());
  lv_obj_remove_style_all(toastBox);
  lv_obj_set_size(toastBox, display::width() - 16, LV_SIZE_CONTENT);
  lv_obj_align(toastBox, LV_ALIGN_BOTTOM_MID, 0, -8);
  lv_obj_set_style_bg_color(toastBox, lv_color_hex(INK), 0);
  lv_obj_set_style_bg_opa(toastBox, LV_OPA_COVER, 0);
  lv_obj_set_style_radius(toastBox, 10, 0);
  lv_obj_set_style_pad_all(toastBox, 10, 0);
  lv_obj_set_clickable(toastBox, false);
  lv_obj_set_width(label(toastBox, "", 14, BG), lv_pct(100));
  lv_obj_set_hidden(toastBox, true);

  Preferences p;
  p.begin("cydm", true);
  if (p.isKey("ssid")) savedSsid = p.getString("ssid"), savedPass = p.getString("pass");
  p.end();
  WiFi.persistent(false);
  WiFi.setHostname(("cydm-" + deviceId().substring(8)).c_str());
  WiFi.onEvent([](arduino_event_t* e) { lostReason = e->event_info.wifi_sta_disconnected.reason; }, ARDUINO_EVENT_WIFI_STA_DISCONNECTED);
  WiFi.mode(WIFI_STA);
  WiFi.setScanMethod(WIFI_ALL_CHANNEL_SCAN);  // the strongest access point instead of the first one
  WiFi.setSleep(false);  // power saving adds up to 100 ms to every ping
  connectSaved();
}

void loop() {
  // First start: ask for a network before anything else.
  static bool first = true;
  if (first && !plugins::pending()) {
    first = false;
    if (!savedSsid.length()) next = wifi;
  }
  wifiLoop();
  if (next) {
    auto f = next;
    next = nullptr;
    // A plugin owns the content area until the plugin loop has stopped it.
    if (plugins::active().length()) plugins::request(""), next = f;
    else f();
  }
  if (wantCalibration) {
    wantCalibration = false;
    display::calibrate();
  }
  static uint32_t tick;
  if (millis() - tick > 1000) {
    tick = millis();
    paint(wifiLabel, LV_STYLE_TEXT_COLOR, WiFi.isConnected() ? GOOD : BAD);
    time_t now = time(nullptr);
    if (now > 1700000000) {
      char t[8];
      strftime(t, sizeof t, "%H:%M", localtime(&now));
      setText(clockLabel, t);
    }
    if (toastUntil && millis() > toastUntil) toastUntil = 0, lv_obj_set_hidden(toastBox, true);
  }
}
}
