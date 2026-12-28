// Copyright (C) 2026 RayvenClaw. Additional permission: see LICENSE-EXCEPTION.
// SPDX-License-Identifier: GPL-3.0-only WITH AdditionRef-CYD-M-exception
#include "api.h"

#include <ArduinoJson.h>
#include <WiFi.h>
#include <esp_http_server.h>
#include "display.h"
#include "hub.h"
#include "plugins.h"
#include "shell.h"
#include "storage.h"

namespace api {
// Only used for IDs and numbers, neither of which ever needs percent-decoding.
static String param(const Request& q, const char* name) {
  char buf[40];
  return httpd_query_key_value(q.query.c_str(), name, buf, sizeof buf) == ESP_OK ? buf : "";
}

// Sends JSON in pieces, because the whole text would need one large block of memory.
struct Pieces {
  Response& r;
  size_t used = 0;
  char buf[1024];
  explicit Pieces(Response& r) : r(r) {}
  size_t write(uint8_t c) { return write(&c, 1); }
  size_t write(const uint8_t* p, size_t n) {
    for (size_t left = n; left;) {
      size_t k = min(left, sizeof buf - used);
      memcpy(buf + used, p, k);
      used += k, p += k, left -= k;
      if (used == sizeof buf) flush();
    }
    return n;
  }
  void flush() { r.write(buf, used), used = 0; }
};

static void json(Response& r, const JsonDocument& d) {
  r.begin(200, "application/json");
  Pieces out(r);
  serializeJson(d, out);
  out.flush();
}

// The plugin list is left out for a caller that already has this revision of it.
static void state(const Request& q, Response& r) {
  JsonDocument d;
  d["version"] = CYDM_VERSION;
  d["id"] = deviceId();
  d["ip"] = WiFi.localIP().toString();
  d["ssid"] = WiFi.SSID();
  d["rssi"] = WiFi.RSSI();
  d["heap"] = freeMemory();
  d["min_heap"] = lowestMemory();
  d["restart"] = restartReason();
  d["uptime"] = millis() / 1000;
  d["active"] = plugins::active();
  d["log"] = logNext();
  JsonObject h = d["hub"].to<JsonObject>();
  h["url"] = hub::url();
  h["status"] = hub::status();
  JsonObject st = d["storage"].to<JsonObject>();
  st["card_mb"] = (uint32_t)(storage::cardSize() >> 20);  // 0 = no card
  st["limit"] = storage::limit();
  JsonObject dev = d["device"].to<JsonObject>();
  dev["name"] = device.name;
  dev["brightness"] = device.brightness;
  dev["dim"] = device.dim;
  dev["flip"] = device.flip;
  dev["invert"] = device.invert;
  dev["tz"] = device.tz;
  dev["autostart"] = device.autostart;
  dev["width"] = display::width();
  dev["height"] = display::height();
  dev["panel"] = display::description();
  String rev(plugins::revision());
  d["plugins_rev"] = rev;
  if (param(q, "plugins") == rev) return json(r, d);
  JsonArray list = d["plugins"].to<JsonArray>();
  for (auto& p : plugins::all()) {
    JsonObject o = list.add<JsonObject>();
    o["id"] = p.id;
    o["hash"] = p.hash;
    o["name"] = p.name;
    o["version"] = p.version;
    o["description"] = p.description;
    o["error"] = p.error;
    JsonDocument form = plugins::schema(p);
    JsonArrayConst schema = form.as<JsonArrayConst>();
    JsonArray settings = o["settings"].to<JsonArray>();
    if (!schema.isNull()) settings.set(schema);
    JsonObject v = o["values"].to<JsonObject>();
    plugins::values(p, v);
    JsonArray secrets = o["secrets"].to<JsonArray>();
    for (JsonObjectConst s : schema) {
      if (s["type"] != "secret") continue;
      const char* key = s["key"];
      if (strlen(v[key] | "")) secrets.add(key);
      v[key] = "";
    }
  }
  json(r, d);
}

static void logs(const Request& q, Response& r) {
  uint32_t since = strtoul(param(q, "since").c_str(), nullptr, 10);
  if (since > logNext()) since = 0;  // the device restarted
  JsonDocument d;
  d["next"] = logNext();
  JsonArray lines = d["lines"].to<JsonArray>();
  logSince(since, [&](const char* text) { lines.add(text); });
  json(r, d);
}

// Bytes 6 to 9, unused in a BMP, hold the number of the picture. A caller that already has it gets an empty answer.
static void screen(const Request& q, Response& r) {
  uint32_t frame = display::frame();
  r.begin(200, "image/bmp");
  if (strtoul(param(q, "have").c_str(), nullptr, 10) == frame) return;
  // BMP, top-down, 16 bit RGB565
  uint32_t w = display::width(), rows = display::height();
  uint32_t h[] = {0, frame, 66, 40, w, -rows, 1 | 16 << 16, 3, w * rows * 2, 0, 0, 0, 0, 0xF800, 0x07E0, 0x001F};
  uint8_t head[66] = {'B', 'M'};
  h[0] = 66 + h[8];
  memcpy(head + 2, h, sizeof h);
  bool ok = r.write((const char*)head, sizeof head);
  // The display stands still meanwhile, so give up on a connection that only trickles.
  uint32_t start = millis();
  display::capture([&](const uint8_t* px, size_t n) { ok = ok && millis() - start < 15000 && r.write((const char*)px, n); });
}

static void source(const String& id, Response& r) {
  File f;
  if (plugins::validId(id)) f = storage::fs().open(plugins::path(id));
  if (!f) return r.text(404, "No such plugin");
  r.begin(200, "text/plain; charset=utf-8");
  char buf[1024];
  while (size_t n = f.read((uint8_t*)buf, sizeof buf))
    if (!r.write(buf, n)) return;
}

static String setDevice(JsonObjectConst d) {
  if (d["name"].is<const char*>()) {
    String err = setName(d["name"].as<String>());
    if (err.length()) return err;
  }
  if (d["autostart"].is<const char*>()) {
    String id = d["autostart"].as<String>();
    if (id.length() && !plugins::validId(id)) return "No such plugin";
    device.autostart = id;
  }
  device.brightness = constrain(d["brightness"] | device.brightness, 5, 255);
  device.dim = constrain(d["dim"] | device.dim, 0, 1440);
  device.flip = d["flip"] | device.flip;
  device.invert = d["invert"] | device.invert;
  if (d["tz"].is<const char*>()) device.tz = d["tz"].as<String>().substring(0, 60);
  saveDevice();
  applyDevice();
  return "";
}

void handle(const Request& q, Response& r) {
  auto is = [&](Request::Method m, const char* path) { return q.method == m && q.path == path; };
  String id = param(q, "id"), err;
  bool wait = false;
  {
    AppLock lock(8000);
    if (!lock.ok) return r.text(503, "The display is busy, for example with touch calibration");
    JsonDocument d;
    bool wantsJson = is(Request::POST, "/api/settings") || is(Request::POST, "/api/device") || is(Request::POST, "/api/hub") || is(Request::POST, "/api/pull");
    if (wantsJson && (deserializeJson(d, q.body) || !d.is<JsonObject>())) return r.text(400, "Not valid JSON");
    JsonObjectConst in = d.as<JsonObjectConst>();

    if (is(Request::GET, "/api/state")) return state(q, r);
    if (is(Request::GET, "/api/log")) return logs(q, r);
    if (is(Request::GET, "/api/screen.bmp")) return screen(q, r);
    if (is(Request::GET, "/api/plugin")) return source(id, r);
    if (is(Request::DELETE, "/api/plugin")) err = plugins::remove(id);
    else if (is(Request::POST, "/api/plugin")) {
      String at = param(q, "at"), size = param(q, "size");
      err = at.length() ? plugins::receive(id, at.toInt(), q.body, q.length) : size.length() ? plugins::install(id, size.toInt()) : plugins::save(id, q.body, q.length);
    }
    else if (is(Request::POST, "/api/settings")) err = plugins::configure(id, in);
    else if (is(Request::POST, "/api/run")) plugins::request(id);
    else if (is(Request::POST, "/api/device")) err = setDevice(in);
    else if (is(Request::POST, "/api/hub")) err = hub::configure(in["url"] | "");
    else if (is(Request::POST, "/api/pull")) err = hub::pull(in["path"] | "");
    else if (is(Request::POST, "/api/calibrate")) shell::requestCalibration();
    else if (is(Request::POST, "/api/tap")) display::tap(param(q, "x").toInt(), param(q, "y").toInt());
    else if (is(Request::POST, "/api/restart")) restartSoon();
    else if (is(Request::POST, "/api/detect")) display::forgetPanel(), restartSoon();
    else return r.text(404, "Not found");
    wait = plugins::pending();
  }
  // Answer once the switch has happened, so the next /api/state shows it.
  for (int i = 0; wait && i < 400; i++) {
    delay(10);
    AppLock lock;
    wait = plugins::pending();
  }
  err.length() ? r.text(400, err) : r.text(200, "ok");
}
}
