// Copyright (C) 2026 RayvenClaw. Additional permission: see LICENSE-EXCEPTION.
// SPDX-License-Identifier: GPL-3.0-only WITH AdditionRef-CYD-M-exception
#include "plugins.h"

#include <Preferences.h>
#include <mbedtls/sha256.h>
#include <memory>
#include "lua_api.h"
#include "net.h"
#include "shell.h"
#include "storage.h"

extern const char pingLua[] asm("_binary_plugins_ping_lua_start");
extern const char haLua[] asm("_binary_plugins_homeassistant_lua_start");

namespace plugins {
static std::vector<Plugin> list;
static String current, wanted;
static bool hasWanted;
static luaapi::Sandbox sandbox;
static uint32_t session, rev;
constexpr size_t ROOM = 64 * 1024;  // enough to check any plugin
// Nobody may be near a display when its plugin stops, so it starts again by itself, less often each time.
constexpr uint32_t RETRY_MIN = 60 * 1000, RETRY_MAX = 60 * 60 * 1000, STABLE = 10 * 60 * 1000;
static uint32_t retryAt, retryDelay, startedAt;
RTC_NOINIT_ATTR static uint32_t crashes;  // in a row; only valid after a crash

bool validId(const String& id) {
  if (!id.length() || id.length() > 24) return false;
  for (char c : id)
    if (!islower(c) && !isdigit(c) && c != '-' && c != '_') return false;
  return true;
}

// On a card both are in one folder that people can find and fill on a computer.
String path(const String& id) { return (storage::card() ? "/plugins/" : "/p/") + id + ".lua"; }
static String configPath(const String& id) { return (storage::card() ? "/plugins/" : "/c/") + id + ".json"; }
const std::vector<Plugin>& all() { return list; }
const String& active() { return current; }
bool pending() { return hasWanted; }
uint32_t revision() { return rev; }
void request(const String& id) { wanted = id, hasWanted = true; }

static Plugin* find(const String& id) {
  for (auto& p : list)
    if (p.id == id) return &p;
  return nullptr;
}

// Puts "<name>.new", which is complete, in the place of the old file. FAT cannot do that in one step, so the old one
// is kept until then as "<name>.bak"; repair() finds it after a power cut.
static bool replace(const String& name) {
  fs::FS& f = storage::fs();
  if (!storage::card()) return f.rename(name + ".new", name);
  String old = name + ".bak";
  f.remove(old);
  bool had = f.exists(name) && f.rename(name, old);
  bool ok = f.rename(name + ".new", name);
  if (!ok && had) f.rename(old, name);
  if (ok && had) f.remove(old);
  return ok;
}

static bool writeFile(const String& name, const char* data, size_t len) {
  File f = storage::fs().open(name + ".new", "w");
  bool ok = f && f.write((const uint8_t*)data, len) == len;
  f.close();
  if (ok) ok = replace(name);
  if (!ok) storage::fs().remove(name + ".new");
  return ok;
}

static String hashOf(File& f) {
  uint8_t buf[512], out[32];
  mbedtls_sha256_context c;
  mbedtls_sha256_init(&c);
  mbedtls_sha256_starts_ret(&c, 0);
  while (size_t n = f.read(buf, sizeof buf)) mbedtls_sha256_update_ret(&c, buf, n);
  mbedtls_sha256_finish_ret(&c, out);
  mbedtls_sha256_free(&c);
  f.seek(0);
  return hex(out, sizeof out);
}

// Leaves the plugin's table on the stack.
// Read in small pieces, so that the text never has to fit into memory next to the program made from it.
static void loadTable(lua_State* L, const char* id, File& file) {
  luaapi::install(L);
  struct Source { File& f; char buf[512]; } src = {file, {}};
  auto read = [](lua_State*, void* p, size_t* n) -> const char* {
    Source& s = *(Source*)p;
    *n = s.f.read((uint8_t*)s.buf, sizeof s.buf);
    return *n ? s.buf : nullptr;
  };
  lua_pushfstring(L, "=%s", id);
  if (lua_load(L, read, &src, lua_tostring(L, -1), "t") != LUA_OK) lua_error(L);
  lua_call(L, 0, 1);
  if (!lua_istable(L, -1)) luaL_error(L, "the file must return a table");
  if (lua_getfield(L, -1, "start") != LUA_TFUNCTION) luaL_error(L, "the returned table needs a start function");
  lua_pop(L, 1);
}

static const char* text(lua_State* L, const char* key, const char* def) {
  int t = lua_getfield(L, -1, key);
  if (t != LUA_TNIL && !lua_isstring(L, -1)) luaL_error(L, "%s must be text", key);
  const char* s = t == LUA_TNIL ? def : lua_tostring(L, -1);
  if (!s) luaL_error(L, "%s is missing", key);
  lua_pop(L, 1);  // still referenced by its table
  return s;
}

static String inspect(Plugin& p, File& file) {
  JsonDocument form;
  luaapi::Sandbox box;
  if (!luaapi::open(box)) return "Out of memory";
  String err;
  luaapi::run(box, err, [&](lua_State* L) {
    loadTable(L, p.id.c_str(), file);
    p.name = text(L, "name", nullptr);
    p.version = text(L, "version", "");
    p.description = text(L, "description", "");
    JsonArray out = form.to<JsonArray>();
    if (lua_getfield(L, -1, "settings") == LUA_TNIL) return;
    luaL_checktype(L, -1, LUA_TTABLE);
    int n = lua_rawlen(L, -1);
    for (int i = 1; i <= n; i++) {
      if (lua_rawgeti(L, -1, i) != LUA_TTABLE) luaL_error(L, "settings[%d] must be a table", i);
      const char *key = text(L, "key", nullptr), *type = text(L, "type", "text");
      bool number = !strcmp(type, "number"), boolean = !strcmp(type, "bool");
      if (!number && !boolean && strcmp(type, "text") && strcmp(type, "lines") && strcmp(type, "secret"))
        luaL_error(L, "setting %s: unknown type '%s'", key, type);
      JsonObject o = out.add<JsonObject>();
      o["key"] = key;
      o["label"] = text(L, "label", key);
      o["type"] = type;
      if (boolean) {
        lua_getfield(L, -1, "default");
        o["default"] = (bool)lua_toboolean(L, -1);
        lua_pop(L, 1);
      } else if (number) {
        lua_getfield(L, -1, "default");
        if (lua_isinteger(L, -1)) o["default"] = (int)lua_tointeger(L, -1);
        else o["default"] = (float)lua_tonumber(L, -1);
        lua_pop(L, 1);
      } else {
        o["default"] = text(L, "default", "");
      }
      lua_pop(L, 1);
    }
  });
  luaapi::close(box);
  serializeJson(form, p.settings);
  return err;
}

// False if there are settings that cannot be read right now. Taking that for "none" would overwrite them at the next save.
static bool saved(const String& id, JsonDocument& doc) {
  if (!storage::ready()) return false;
  if (!storage::fs().exists(configPath(id))) return true;
  File f = storage::fs().open(configPath(id));
  return f && deserializeJson(doc, f) != DeserializationError::NoMemory;
}

JsonDocument schema(const Plugin& p) {
  JsonDocument d;
  deserializeJson(d, p.settings);
  return d;
}

bool values(const Plugin& p, JsonObject out) {
  JsonDocument have, form = schema(p);
  bool ok = saved(p.id, have);
  for (JsonObjectConst s : form.as<JsonArrayConst>()) {
    const char* key = s["key"];
    JsonVariantConst v = have[key];
    if (v.isNull()) v = s["default"];
    out[key] = v;
  }
  return ok;
}

String configure(const String& id, JsonObjectConst in) {
  Plugin* p = find(id);
  if (!p) return "No such plugin";
  JsonDocument out;
  if (!values(*p, out.to<JsonObject>())) return "The saved settings cannot be read";
  JsonDocument form = schema(*p);
  for (JsonObjectConst s : form.as<JsonArrayConst>()) {
    const char* key = s["key"];
    const char* type = s["type"];
    JsonVariantConst v = in[key];
    if (v.isNull()) continue;
    bool ok = !strcmp(type, "number") ? v.is<float>() : !strcmp(type, "bool") ? v.is<bool>() : v.is<const char*>();
    if (!ok) return String(s["label"].as<const char*>()) + ": wrong kind of value";
    out[key] = v;
  }
  String json;
  serializeJson(out, json);
  if (!writeFile(configPath(id), json.c_str(), json.length())) return "Storage is full";
  rev++;
  if (id == current) request(id);
  return "";
}

// In a task of its own, so that the web server and the hub connection need no stack big enough for Lua.
static String inspectApart(Plugin& p, File& file) {
  struct Work { Plugin& p; File& file; String err; TaskHandle_t caller; } w = {p, file, "", xTaskGetCurrentTaskHandle()};
  auto run = [](void* arg) {
    Work& w = *(Work*)arg;
    w.err = inspect(w.p, w.file);
    xTaskNotifyGive(w.caller);
    vTaskDelete(nullptr);
  };
  if (xTaskCreatePinnedToCore(run, "inspect", 10240, &w, 1, nullptr, 1) != pdPASS) return "Not enough memory";
  ulTaskNotifyTake(pdTRUE, portMAX_DELAY);
  return w.err;
}

String receive(const String& id, size_t at, const char* data, size_t len) {
  if (!validId(id)) return "File names may use a-z, 0-9, - and _, up to 24 characters";
  if (at + len > storage::limit()) return "The limit is " + String(storage::limit() / 1024) + " KB" + (storage::card() ? "" : ", more with an SD card");
  File f = storage::fs().open(path(id) + ".new", at ? "a" : "w");
  if (!f) return "The file cannot be written";
  // Not for the first part: size() of a file that was just created is not valid yet.
  if (at && f.size() != at) return "The parts of the file do not fit together";
  return f.write((const uint8_t*)data, len) == len ? "" : "Storage is full";
}

String install(const String& id, size_t size) {
  if (!validId(id)) return "No such plugin";
  String staged = path(id) + ".new", err;
  Plugin p;
  p.id = id;
  if (sandbox.L && freeMemory() < ROOM) {  // checking the new one needs the room of the running one
    suspend();
    request(current);
    net::settle();
  }
  {
    File f = storage::fs().open(staged);
    if (!f || f.size() != size) err = "The file did not arrive completely";
    else p.hash = hashOf(f), err = inspectApart(p, f);
  }
  if (!err.length() && !replace(path(id))) err = "Storage is full";
  if (err.length()) {
    storage::fs().remove(staged);
    return err;
  }
  rev++;
  if (Plugin* old = find(id)) *old = std::move(p);
  else list.push_back(std::move(p));
  if (id == current) request(id);
  return "";
}

String save(const String& id, const char* src, size_t len) {
  String err = receive(id, 0, src, len);
  return err.length() ? err : install(id, len);
}

String remove(const String& id) {
  Plugin* p = find(id);
  if (!p) return "No such plugin";
  rev++;
  storage::fs().remove(path(id));
  storage::fs().remove(configPath(id));
  list.erase(list.begin() + (p - list.data()));
  if (id == current || !current.length()) request("");  // the launcher shows the list
  return "";
}

static void stop() {
  if (!sandbox.L) return;
  luaapi::detach();
  luaapi::close(sandbox);
}

void suspend() {
  stop();
  retryAt = 0;
}

static void failed(const String& id, const String& err) {
  stop();
  logLine("%s stopped: %s", id.c_str(), err.c_str());
  Plugin* p = find(id);
  if (p) p->error = err;
  rev++;
  if (millis() - startedAt > STABLE) retryDelay = 0;
  retryDelay = retryDelay ? min(retryDelay * 2, RETRY_MAX) : RETRY_MIN;
  retryAt = (millis() + retryDelay) | 1;
  shell::error(p ? p->name : id, err, retryDelay / 60000);
}

static void remember(const String& id) {
  Preferences prefs;
  prefs.begin("cydm", false);
  if (prefs.getString("active", "") != id) prefs.putString("active", id);
  prefs.end();
}

static void start(const String& id) {
  stop();
  retryAt = 0;
  startedAt = millis();
  Plugin* p = find(id);
  current = p ? id : "";
  remember(current);
  if (!p) return shell::home();
  if (p->error.length()) p->error = "", rev++;
  lv_obj_t* root = shell::page(p->name.c_str());
  // Without a plugin over 100 KB are free. Less means that https of the last one has not ended yet.
  if (freeMemory() < 90 * 1024) {
    lv_refr_now(nullptr);
    net::settle();
  }
  JsonDocument cfg;
  if (!values(*p, cfg.to<JsonObject>())) return failed(id, "The settings cannot be read");
  File src = storage::fs().open(path(id));
  if (!src) return failed(id, "The file cannot be read");
  if (!luaapi::open(sandbox)) return failed(id, "Out of memory");
  luaapi::attach(&sandbox, ++session, root);
  String err;
  bool ok = luaapi::run(sandbox, err, [&](lua_State* L) {
    loadTable(L, id.c_str(), src);
    lua_getfield(L, -1, "start");
    luaapi::pushJson(L, cfg.as<JsonVariantConst>());
    lua_call(L, 1, 0);
  });
  if (!ok) return failed(id, err);
  lua_gc(sandbox.L, LUA_GCCOLLECT);  // what compiling left behind
  logLine("%s started, %u KB of Lua memory, %u KB free", id.c_str(), sandbox.used / 1024, (unsigned)freeMemory() / 1024);
}

static std::vector<String> names(fs::FS& f, const char* dir) {
  std::vector<String> out;
  File d = f.open(dir);
  while (File e = d ? d.openNextFile() : File())
    if (!e.isDirectory()) out.push_back(e.name());
  return out;
}

// After a power cut in the middle of a change.
static void repair(const char* dir) {
  fs::FS& f = storage::fs();
  for (auto& n : names(f, dir)) {
    String full = String(dir) + "/" + n;
    if (n.endsWith(".new")) f.remove(full);
    if (!n.endsWith(".bak")) continue;
    String original = full.substring(0, full.length() - 4);
    if (f.exists(original)) f.remove(full);
    else f.rename(full, original);
  }
}

// A card without the folder gets everything the display has in its flash. The folder has its final name only when complete.
static bool fillCard() {
  fs::FS &to = storage::fs(), &from = storage::internal();
  if (to.exists("/plugins")) return true;
  to.mkdir("/plugins.tmp");
  for (const char* dir : {"/p", "/c"}) {
    for (auto& n : names(from, dir)) {
      File in = from.open(String(dir) + "/" + n), out = to.open("/plugins.tmp/" + n, "w");
      uint8_t buf[512];
      if (!in || !out) return false;
      while (size_t k = in.read(buf, sizeof buf))
        if (out.write(buf, k) != k) return false;
    }
  }
  if (!to.rename("/plugins.tmp", "/plugins")) return false;
  logLine("Copied the plugins and their settings to the SD card");
  return true;
}

static void load() {
  list.clear();
  if (storage::card() && !fillCard()) {
    logLine("The SD card cannot be written to, so it is not used");
    storage::reject();
  }
  const char* dir = storage::card() ? "/plugins" : "/p";
  repair(dir);
  for (auto& n : names(storage::fs(), dir)) {
    String id = n.substring(0, n.length() - 4);
    if (!n.endsWith(".lua") || !validId(id)) continue;
    if (freeMemory() < 70 * 1024) {
      logLine("Too many plugins: %s and the rest are left out", id.c_str());
      break;
    }
    Plugin p;
    p.id = p.name = id;
    File f = storage::fs().open(path(id));
    if (!f) p.error = "The file cannot be read";
    else if (f.size() > storage::limit()) p.error = "The file is too large";
    else p.hash = hashOf(f), p.error = inspect(p, f);
    list.push_back(std::move(p));
  }
  rev++;
}

static String lastActive() {
  Preferences prefs;
  prefs.begin("cydm", true);
  return prefs.isKey("active") ? prefs.getString("active") : "";
}

// The other storage may have other plugins. What ran last is not forgotten if it is missing there: the card may come back.
static void moved() {
  stop();
  retryAt = 0;
  load();
  String last = lastActive();
  if (find(last)) return request(last);
  current = "";
  shell::home();
}

static void watchCard() {
  storage::Change c = storage::poll();
  if (c == storage::UNFORMATTED) {
    // It takes longer than a new firmware has to prove itself, and the restart would hit it in the middle.
    if (onProbation()) return;
    suspend();
    logLine("The SD card has no FAT file system and is being formatted");
    shell::message("Formatting the SD card.\nDo not unplug the display.");
    lv_refr_now(nullptr);
    Unwatched pause;
    if (storage::format()) logLine("The SD card is formatted");
    moved();
  }
  if (c == storage::MOVED) {
    moved();
    shell::toast(storage::card() ? "Plugins are now on the SD card" : "SD card removed. Using the plugins in the display.");
  }
}

void begin() {
  rev = esp_random();  // so that a restart never repeats one
  storage::begin();
  fs::FS& flash = storage::internal();
  if (!flash.exists("/p")) {
    flash.mkdir("/p");
    flash.mkdir("/c");
    for (auto& p : {std::make_pair("/p/ping.lua", pingLua), std::make_pair("/p/homeassistant.lua", haLua)}) {
      File f = flash.open(p.first, "w");
      f.write((const uint8_t*)p.second, strlen(p.second));
    }
  }
  load();
  // After a crash of another plugin this one can start at once. If it crashed itself, it has to wait like any other.
  String last = lastActive(), first = find(device.autostart) ? device.autostart : last;
  esp_reset_reason_t why = esp_reset_reason();
  if (first == last && last.length() && (why == ESP_RST_PANIC || why == ESP_RST_INT_WDT || why == ESP_RST_TASK_WDT || why == ESP_RST_WDT)) {
    if (find(last)) {
      retryDelay = crashes ? min(RETRY_MIN << min(crashes - 1, 6u), RETRY_MAX) : 0;
      crashes++;
      current = last;
      return failed(last, "The device crashed while this was running");
    }
  }
  crashes = 0;
  request(first);
}

void loop() {
  watchCard();
  net::poll(luaapi::deliver);
  luaapi::poll();
  String err;
  if (luaapi::takeError(err)) failed(current, err);
  if (crashes && millis() > RETRY_MAX) crashes = 0;
  if (retryAt && (int32_t)(millis() - retryAt) >= 0) request(current);
  if (hasWanted) {
    String id = wanted;
    hasWanted = false;
    start(id);
  }
}
}
