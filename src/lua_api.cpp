// Copyright (C) 2026 RayvenClaw. Additional permission: see LICENSE-EXCEPTION.
// SPDX-License-Identifier: GPL-3.0-only WITH AdditionRef-CYD-M-exception
#include "lua_api.h"

#include <WiFi.h>
#include <lwip/sockets.h>
#include <mbedtls/sha256.h>
#include <math.h>
#include <algorithm>
#include "display.h"
#include "miner.h"
#include "shell.h"

namespace luaapi {
constexpr size_t MEMORY_LIMIT = 80 * 1024;
constexpr size_t RESERVE = 20 * 1024;  // Wi-Fi, the hub and the display fail without it
constexpr uint32_t TIME_LIMIT = 3000;

static Sandbox* cur;
static uint32_t session;
static lv_obj_t* root;
static bool failed;
static String failure;

// ---- sandbox

static void* alloc(void* ud, void* ptr, size_t osize, size_t nsize) {
  Sandbox* s = (Sandbox*)ud;
  if (!ptr) osize = 0;
  if (!nsize) {
    free(ptr);
    s->used -= osize;
    return nullptr;
  }
  if (nsize > osize && s->used + nsize - osize > MEMORY_LIMIT) return nullptr;
  // Asking costs more than a small allocation, so those are only sampled. After a refusal every
  // one is checked, because Lua collects garbage and tries the same allocation again.
  static uint8_t unchecked;
  if (nsize > osize && (nsize >= 512 || ++unchecked >= 32)) {
    unchecked = 31;
    if (freeMemory() < RESERVE + nsize) return nullptr;
    unchecked = 0;
  }
  void* p = realloc(ptr, nsize);
  if (p) s->used += nsize - osize;
  return p;
}

static Sandbox* self(lua_State* L) { return *(Sandbox**)lua_getextraspace(L); }

static void watchdog(lua_State* L, lua_Debug*) {
  if ((int32_t)(millis() - self(L)->deadline) > 0) luaL_error(L, "ran for more than %d seconds without returning", TIME_LIMIT / 1000);
}

bool open(Sandbox& s) {
  s.used = 0;
  s.L = lua_newstate(alloc, &s);
  if (!s.L) return false;
  *(Sandbox**)lua_getextraspace(s.L) = &s;
  lua_sethook(s.L, watchdog, LUA_MASKCOUNT, 10000);
  lua_gc(s.L, LUA_GCINC, 120, 400, 0);  // by default garbage may take as much memory as everything in use
  return true;
}

void close(Sandbox& s) {
  if (!s.L) return;
  s.deadline = millis() + TIME_LIMIT;
  lua_close(s.L);
  s.L = nullptr;
}

bool run(Sandbox& s, String& error, const std::function<void(lua_State*)>& fn) {
  int top = lua_gettop(s.L);
  s.deadline = millis() + TIME_LIMIT;
  lua_pushcfunction(s.L, [](lua_State* L) -> int {
    auto* f = (const std::function<void(lua_State*)>*)lua_touserdata(L, 1);
    lua_settop(L, 0);
    (*f)(L);
    return 0;
  });
  lua_pushlightuserdata(s.L, (void*)&fn);
  bool ok = lua_pcall(s.L, 1, 0, 0) == LUA_OK;
  if (!ok) {
    const char* m = lua_tostring(s.L, -1);
    error = m ? m : "unknown error";
  }
  lua_settop(s.L, top);
  return ok;
}

// A C++ object owned by Lua's collector, so an error raised half way does not leak it.
template <class T>
static T*& box(lua_State* L) {
  T** p = (T**)lua_newuserdatauv(L, sizeof(T*), 0);
  *p = nullptr;
  lua_createtable(L, 0, 1);
  lua_pushcfunction(L, [](lua_State* L) -> int {
    T** p = (T**)lua_touserdata(L, 1);
    delete *p;
    *p = nullptr;
    return 0;
  });
  lua_setfield(L, -2, "__gc");
  lua_setmetatable(L, -2);
  return *p;
}

static void live(lua_State* L) {
  if (self(L) != cur) luaL_error(L, "this can only be used once start() has been called");
}

static void fail(const String& e) {
  if (failed) return;
  failed = true;
  failure = e;
}

static void callback(int ref, const std::function<int(lua_State*)>& push) {
  if (!cur || failed || ref == LUA_NOREF) return;
  String err;
  if (!run(*cur, err, [&](lua_State* L) {
        lua_rawgeti(L, LUA_REGISTRYINDEX, ref);
        lua_call(L, push(L), 0);
      }))
    fail(err);
}

// ---- option tables

static bool field(lua_State* L, int t, const char* k) {
  if (lua_getfield(L, t, k) != LUA_TNIL) return true;
  lua_pop(L, 1);
  return false;
}

static int num(lua_State* L, int t, const char* k, int def) {
  if (!field(L, t, k)) return def;
  if (!lua_isnumber(L, -1)) luaL_error(L, "%s must be a number", k);
  int v = lroundf(lua_tonumber(L, -1));
  lua_pop(L, 1);
  return v;
}

static int fnRef(lua_State* L, int t, const char* k) {
  if (!field(L, t, k)) return LUA_NOREF;
  if (!lua_isfunction(L, -1)) luaL_error(L, "%s must be a function", k);
  return luaL_ref(L, LUA_REGISTRYINDEX);
}

static uint32_t color(lua_State* L, int i) {
  if (lua_type(L, i) == LUA_TNUMBER) return lua_tointeger(L, i) & 0xFFFFFF;
  static const struct { const char* n; uint32_t c; } names[] = {
      {"ink", shell::INK}, {"muted", shell::MUTED}, {"accent", shell::ACCENT}, {"tile", shell::TILE},
      {"good", shell::GOOD}, {"warn", shell::WARN}, {"bad", shell::BAD}, {"background", shell::BG}};
  const char* s = lua_tostring(L, i);
  for (auto& n : names)
    if (s && !strcmp(n.n, s)) return n.c;
  luaL_error(L, "unknown color '%s'", s ? s : luaL_typename(L, i));
  return 0;
}

// ---- widgets

enum Kind { LABEL, BUTTON, TILE, SWITCH, SLIDER, BAR, GAUGE, CHART, GRID };
struct Widget {
  lv_obj_t* obj;
  lv_obj_t *a, *b;  // inner labels
  lv_chart_series_t* series;
  Kind kind;
  int self, click, change;
  int cols, rowH;
};

static Widget* check(lua_State* L, int i) {
  Widget* w = (Widget*)luaL_checkudata(L, i, "widget");
  if (!w->obj) luaL_error(L, "this widget was removed by ui.clear()");
  return w;
}

static void setLabel(lua_State* L, int t, const char* k, lv_obj_t* label) {
  if (!label || !field(L, t, k)) return;
  shell::setText(label, luaL_tolstring(L, -1, nullptr));
  lua_pop(L, 2);
}

static void setValue(Widget* w, int v) {
  switch (w->kind) {
    case SLIDER: lv_slider_set_value(w->obj, v, LV_ANIM_OFF); break;
    case BAR: lv_bar_set_value(w->obj, v, LV_ANIM_OFF); break;
    case GAUGE:
      lv_arc_set_value(w->obj, v);
      shell::setText(w->a, String(v).c_str());
      break;
    default: break;
  }
}

static void apply(lua_State* L, Widget* w, int t) {
  lv_obj_t* o = w->obj;
  if (field(L, t, "x")) lua_pop(L, 1), lv_obj_set_x(o, num(L, t, "x", 0));
  if (field(L, t, "y")) lua_pop(L, 1), lv_obj_set_y(o, num(L, t, "y", 0));
  if (field(L, t, "w")) lua_pop(L, 1), lv_obj_set_width(o, num(L, t, "w", 0));
  if (field(L, t, "h")) lua_pop(L, 1), lv_obj_set_height(o, num(L, t, "h", 0));
  if (field(L, t, "hidden")) {
    lv_obj_set_hidden(o, lua_toboolean(L, -1));
    lua_pop(L, 1);
  }
  if (w->kind != TILE) setLabel(L, t, "text", w->kind == LABEL ? o : w->a);
  if (w->kind == TILE) {
    setLabel(L, t, "title", w->a);
    setLabel(L, t, "value", w->b);
    if (field(L, t, "active")) {
      bool on = lua_toboolean(L, -1);
      lua_pop(L, 1);
      shell::surface(o, on ? shell::ACCENT : shell::TILE);
      shell::paint(w->a, LV_STYLE_TEXT_COLOR, on ? shell::BG : shell::MUTED);
      shell::paint(w->b, LV_STYLE_TEXT_COLOR, on ? shell::BG : shell::INK);
    }
  }
  if (w->kind == SLIDER || w->kind == BAR || w->kind == GAUGE) {
    if (field(L, t, "value")) lua_pop(L, 1), setValue(w, num(L, t, "value", 0));
  }
  if (w->kind == SWITCH && field(L, t, "value")) {
    lua_toboolean(L, -1) ? lv_obj_add_state(o, LV_STATE_CHECKED) : lv_obj_remove_state(o, LV_STATE_CHECKED);
    lua_pop(L, 1);
  }
  if (field(L, t, "color")) {
    uint32_t c = color(L, -1);
    lua_pop(L, 1);
    switch (w->kind) {
      case LABEL: shell::paint(o, LV_STYLE_TEXT_COLOR, c); break;
      case BUTTON: case TILE: shell::surface(o, c); break;
      case SWITCH: shell::paint(o, LV_STYLE_BG_COLOR, c, (lv_style_selector_t)LV_PART_INDICATOR | (lv_style_selector_t)LV_STATE_CHECKED); break;
      case SLIDER: shell::paint(o, LV_STYLE_BG_COLOR, c, LV_PART_KNOB);  // fall through
      case BAR: shell::paint(o, LV_STYLE_BG_COLOR, c, LV_PART_INDICATOR); break;
      case GAUGE: shell::paint(o, LV_STYLE_ARC_COLOR, c, LV_PART_INDICATOR); break;
      case CHART: lv_chart_set_series_color(o, w->series, lv_color_hex(c)); break;
      case GRID: break;
    }
  }
}

static void onEvent(lv_event_t* e) {
  Widget* w = (Widget*)lv_event_get_user_data(e);
  switch (lv_event_get_code(e)) {
    case LV_EVENT_DELETE:
      w->obj = nullptr;
      if (cur) {
        luaL_unref(cur->L, LUA_REGISTRYINDEX, w->click);
        luaL_unref(cur->L, LUA_REGISTRYINDEX, w->change);
        luaL_unref(cur->L, LUA_REGISTRYINDEX, w->self);
      }
      break;
    case LV_EVENT_CLICKED:
      callback(w->click, [](lua_State*) { return 0; });
      break;
    case LV_EVENT_VALUE_CHANGED:
    case LV_EVENT_RELEASED: {
      // A slider reports once, on release, so a drag does not become a flood of requests.
      if ((lv_event_get_code(e) == LV_EVENT_RELEASED) != (w->kind == SLIDER)) break;
      Kind kind = w->kind;
      int v = kind == SLIDER ? lv_slider_get_value(w->obj) : lv_obj_has_state(w->obj, LV_STATE_CHECKED);
      callback(w->change, [=](lua_State* L) {
        kind == SLIDER ? lua_pushinteger(L, v) : lua_pushboolean(L, v);
        return 1;
      });
      break;
    }
    default: break;
  }
}

static lv_obj_t* innerLabel(lv_obj_t* parent, int size, uint32_t c) {
  lv_obj_t* l = lv_label_create(parent);
  lv_obj_set_style_text_font(l, shell::font(size), 0);
  lv_obj_set_style_text_color(l, lv_color_hex(c), 0);
  lv_label_set_text(l, "");
  return l;
}

template <Kind K>
static int create(lua_State* L) {
  live(L);
  luaL_checktype(L, 1, LUA_TTABLE);
  lua_settop(L, 1);
  Widget* parent = nullptr;
  if (field(L, 1, "parent")) {
    parent = check(L, -1);
    if (parent->kind != GRID) luaL_error(L, "parent must be a ui.grid");
    lua_pop(L, 1);
  }
  Widget* w = (Widget*)lua_newuserdatauv(L, sizeof(Widget), 0);
  memset(w, 0, sizeof *w);
  w->kind = K;
  w->click = w->change = w->self = LUA_NOREF;
  luaL_setmetatable(L, "widget");
  lua_pushvalue(L, -1);
  w->self = luaL_ref(L, LUA_REGISTRYINDEX);
  w->click = fnRef(L, 1, "on_click");
  w->change = fnRef(L, 1, "on_change");
  int size = num(L, 1, "size", 20), lo = num(L, 1, "min", 0), hi = num(L, 1, "max", 100);
  if (hi <= lo) hi = lo + 1;
  w->cols = constrain(num(L, 1, "cols", 2), 1, 6);
  w->rowH = num(L, 1, "row_h", 68);

  lv_obj_t* p = parent ? parent->obj : root;
  lv_obj_t* o = nullptr;
  switch (K) {
    case LABEL:
      o = innerLabel(p, size, shell::INK);
      if (field(L, 1, "align")) {
        const char* a = luaL_checkstring(L, -1);
        lv_obj_set_style_text_align(o, *a == 'r' ? LV_TEXT_ALIGN_RIGHT : *a == 'c' ? LV_TEXT_ALIGN_CENTER : LV_TEXT_ALIGN_LEFT, 0);
        lua_pop(L, 1);
      }
      break;
    case BUTTON:
      o = lv_button_create(p);
      shell::surface(o, shell::TILE);
      lv_obj_set_size(o, 120, 44);
      w->a = innerLabel(o, 14, shell::INK);
      lv_obj_center(w->a);
      break;
    case TILE:
      o = lv_button_create(p);
      shell::surface(o, shell::TILE);
      lv_obj_set_style_pad_all(o, 8, 0);
      lv_obj_set_size(o, 148, 68);
      if (w->click == LUA_NOREF) lv_obj_set_clickable(o, false);
      w->a = innerLabel(o, 14, shell::MUTED);
      w->b = innerLabel(o, 20, shell::INK);
      for (lv_obj_t* l : {w->a, w->b}) {
        lv_label_set_long_mode(l, LV_LABEL_LONG_MODE_DOTS);
        lv_obj_set_size(l, lv_pct(100), lv_font_get_line_height(shell::font(l == w->a ? 14 : 20)));
      }
      lv_obj_align(w->a, LV_ALIGN_TOP_LEFT, 0, 0);
      lv_obj_align(w->b, LV_ALIGN_BOTTOM_LEFT, 0, 0);
      break;
    case SWITCH: o = lv_switch_create(p); break;
    case SLIDER:
      o = lv_slider_create(p);
      lv_slider_set_range(o, lo, hi);
      break;
    case BAR:
      o = lv_bar_create(p);
      lv_bar_set_range(o, lo, hi);
      break;
    case GAUGE:
      o = lv_arc_create(p);
      lv_obj_set_size(o, 120, 120);
      lv_arc_set_range(o, lo, hi);
      lv_obj_set_clickable(o, false);
      lv_obj_remove_style(o, nullptr, LV_PART_KNOB);
      w->a = innerLabel(o, 28, shell::INK);
      lv_obj_center(w->a);
      break;
    case CHART:
      o = lv_chart_create(p);
      lv_obj_set_size(o, 296, 100);
      shell::surface(o, shell::TILE);
      lv_obj_set_style_pad_all(o, 5, 0);
      lv_obj_set_style_line_color(o, lv_color_hex(shell::LINE), 0);
      lv_obj_set_style_size(o, 0, 0, LV_PART_INDICATOR);
      lv_chart_set_type(o, LV_CHART_TYPE_LINE);
      lv_chart_set_div_line_count(o, 3, 0);
      lv_chart_set_point_count(o, constrain(num(L, 1, "points", 60), 2, 300));
      lv_chart_set_axis_range(o, LV_CHART_AXIS_PRIMARY_Y, lo, hi);
      w->series = lv_chart_add_series(o, lv_color_hex(shell::ACCENT), LV_CHART_AXIS_PRIMARY_Y);
      break;
    case GRID:
      o = lv_obj_create(p);
      lv_obj_remove_style_all(o);
      lv_obj_set_size(o, lv_pct(100), LV_SIZE_CONTENT);
      lv_obj_set_style_pad_all(o, 6, 0);
      lv_obj_set_style_pad_gap(o, 6, 0);
      lv_obj_set_flex_flow(o, LV_FLEX_FLOW_ROW_WRAP);
      break;
  }
  w->obj = o;
  lv_obj_add_event_cb(o, onEvent, LV_EVENT_ALL, w);
  if (parent) lv_obj_set_size(o, (display::width() - 12 - 6 * (parent->cols - 1)) / parent->cols, parent->rowH);
  if (K == SLIDER || K == BAR || K == GAUGE) setValue(w, lo);
  apply(L, w, 1);
  return 1;
}

static int widgetSet(lua_State* L) {
  Widget* w = check(L, 1);
  luaL_checktype(L, 2, LUA_TTABLE);
  apply(L, w, 2);
  return 0;
}

static int widgetPush(lua_State* L) {
  Widget* w = check(L, 1);
  if (w->kind != CHART) return luaL_error(L, "push() only works on a ui.chart");
  lv_chart_set_next_value(w->obj, w->series, lua_isnoneornil(L, 2) ? LV_CHART_POINT_NONE : (int32_t)lroundf(luaL_checknumber(L, 2)));
  return 0;
}

// ---- timers

struct Timer { lv_timer_t* t; int self, fn; bool once; };
static std::vector<lv_timer_t*> timers;

static void stopTimer(Timer* t) {
  if (!t->t) return;
  timers.erase(std::find(timers.begin(), timers.end(), t->t));
  lv_timer_delete(t->t);
  t->t = nullptr;
  luaL_unref(cur->L, LUA_REGISTRYINDEX, t->fn);
  luaL_unref(cur->L, LUA_REGISTRYINDEX, t->self);
}

static void onTimer(lv_timer_t* lt) {
  Timer* t = (Timer*)lv_timer_get_user_data(lt);
  bool once = t->once;
  callback(t->fn, [=](lua_State* L) {
    if (once) stopTimer(t);
    return 0;
  });
}

template <bool ONCE>
static int timerNew(lua_State* L) {
  live(L);
  int ms = lroundf(luaL_checknumber(L, 1));
  luaL_checktype(L, 2, LUA_TFUNCTION);
  Timer* t = (Timer*)lua_newuserdatauv(L, sizeof(Timer), 0);
  *t = {nullptr, LUA_NOREF, LUA_NOREF, ONCE};
  luaL_setmetatable(L, "timer");
  lua_pushvalue(L, 2);
  t->fn = luaL_ref(L, LUA_REGISTRYINDEX);
  lua_pushvalue(L, -1);
  t->self = luaL_ref(L, LUA_REGISTRYINDEX);
  t->t = lv_timer_create(onTimer, max(ms, 10), t);
  timers.push_back(t->t);
  return 1;
}

static int timerStop(lua_State* L) {
  stopTimer((Timer*)luaL_checkudata(L, 1, "timer"));
  return 0;
}

// os.clock is a float, which cannot tell milliseconds apart after a day.
static int timerMs(lua_State* L) {
  lua_pushinteger(L, (lua_Integer)millis());
  return 1;
}

static void deleteTimers() {
  for (lv_timer_t* t : timers) lv_timer_delete(t);
  timers.clear();
}

// ---- json

static void encodeScalar(lua_State* L, luaL_Buffer* b, int i) {
  char tmp[24];
  switch (lua_type(L, i)) {
    case LUA_TNIL: luaL_addstring(b, "null"); break;
    case LUA_TBOOLEAN: luaL_addstring(b, lua_toboolean(L, i) ? "true" : "false"); break;
    case LUA_TNUMBER:
      if (lua_isinteger(L, i)) snprintf(tmp, sizeof tmp, "%d", (int)lua_tointeger(L, i));
      else if (isfinite(lua_tonumber(L, i))) snprintf(tmp, sizeof tmp, "%.7g", (double)lua_tonumber(L, i));
      else strcpy(tmp, "null");
      luaL_addstring(b, tmp);
      break;
    case LUA_TSTRING: {
      size_t n;
      const char* s = lua_tolstring(L, i, &n);
      luaL_addchar(b, '"');
      for (size_t k = 0; k < n; k++) {
        uint8_t c = s[k];
        if (c == '"' || c == '\\') {
          luaL_addchar(b, '\\');
          luaL_addchar(b, c);
        } else if (c < 0x20) {
          snprintf(tmp, sizeof tmp, "\\u%04x", c);
          luaL_addstring(b, tmp);
        } else {
          luaL_addchar(b, c);
        }
      }
      luaL_addchar(b, '"');
      break;
    }
    default: luaL_error(L, "json: cannot encode a %s", luaL_typename(L, i));
  }
}

// luaL_Buffer needs a balanced stack, so tables are assembled from finished pieces instead.
static void encodeAny(lua_State* L, int i, int depth) {
  i = lua_absindex(L, i);
  luaL_checkstack(L, 8, "json");
  if (depth > 12) luaL_error(L, "json: nested too deeply");
  if (!lua_istable(L, i)) {
    luaL_Buffer b;
    luaL_buffinit(L, &b);
    encodeScalar(L, &b, i);
    luaL_pushresult(&b);
    return;
  }
  size_t n = lua_rawlen(L, i);
  lua_newtable(L);
  int parts = lua_gettop(L), count = 0;
  if (n) {
    for (size_t k = 1; k <= n; k++) {
      lua_rawgeti(L, i, k);
      encodeAny(L, -1, depth + 1);
      lua_rawseti(L, parts, ++count);
      lua_pop(L, 1);
    }
  } else {
    for (lua_pushnil(L); lua_next(L, i);) {
      if (lua_type(L, -2) != LUA_TSTRING) luaL_error(L, "json: object keys must be strings");
      encodeAny(L, -2, depth + 1);
      lua_pushliteral(L, ":");
      encodeAny(L, -3, depth + 1);
      lua_concat(L, 3);
      lua_rawseti(L, parts, ++count);
      lua_pop(L, 1);
    }
  }
  luaL_Buffer b;
  luaL_buffinit(L, &b);
  luaL_addchar(&b, n ? '[' : '{');
  for (int k = 1; k <= count; k++) {
    if (k > 1) luaL_addchar(&b, ',');
    lua_rawgeti(L, parts, k);
    luaL_addvalue(&b);
  }
  luaL_addchar(&b, n ? ']' : '}');
  luaL_pushresult(&b);
  lua_remove(L, parts);
}

static int jsonEncode(lua_State* L) {
  luaL_checkany(L, 1);
  encodeAny(L, 1, 0);
  return 1;
}

void pushJson(lua_State* L, JsonVariantConst v) {
  luaL_checkstack(L, 4, "json");
  if (v.is<JsonObjectConst>()) {
    lua_newtable(L);
    for (JsonPairConst kv : v.as<JsonObjectConst>()) {
      pushJson(L, kv.value());
      lua_setfield(L, -2, kv.key().c_str());
    }
  } else if (v.is<JsonArrayConst>()) {
    lua_newtable(L);
    int i = 0;
    for (JsonVariantConst e : v.as<JsonArrayConst>()) {
      pushJson(L, e);
      lua_rawseti(L, -2, ++i);
    }
  } else if (v.is<bool>()) {
    lua_pushboolean(L, v.as<bool>());
  } else if (v.is<int32_t>()) {
    lua_pushinteger(L, v.as<int32_t>());
  } else if (v.is<float>()) {
    lua_pushnumber(L, v.as<float>());
  } else if (v.is<const char*>()) {
    lua_pushstring(L, v.as<const char*>());
  } else {
    lua_pushnil(L);
  }
}

static int jsonDecode(lua_State* L) {
  size_t n;
  const char* s = luaL_checklstring(L, 1, &n);
  JsonDocument*& doc = box<JsonDocument>(L);
  doc = new JsonDocument;
  DeserializationError e = deserializeJson(*doc, s, n);
  if (e) return luaL_error(L, "json: %s", e.c_str());
  pushJson(L, doc->as<JsonVariantConst>());
  delete doc;
  doc = nullptr;
  return 1;
}

// ---- network

template <bool POST>
static int httpCall(lua_State* L) {
  live(L);
  const char* url = luaL_checkstring(L, 1);
  luaL_checktype(L, 2, LUA_TTABLE);
  luaL_checktype(L, 3, LUA_TFUNCTION);
  net::Job*& job = box<net::Job>(L);
  job = new net::Job;
  job->url = url;
  job->post = POST;
  job->session = session;
  if (field(L, 2, "headers")) {
    luaL_checktype(L, -1, LUA_TTABLE);
    for (lua_pushnil(L); lua_next(L, -2); lua_pop(L, 1)) {
      if (lua_type(L, -2) != LUA_TSTRING || !lua_isstring(L, -1)) luaL_error(L, "headers must be strings");
      job->headers.emplace_back(lua_tostring(L, -2), lua_tostring(L, -1));
    }
    lua_pop(L, 1);
  }
  if (field(L, 2, "body")) {
    size_t n;
    const char* b = luaL_checklstring(L, -1, &n);
    job->body.assign(b, n);
    lua_pop(L, 1);
  }
  if (field(L, 2, "ca")) {
    job->ca = luaL_checkstring(L, -1);
    lua_pop(L, 1);
  }
  lua_pushvalue(L, 3);
  job->ref = luaL_ref(L, LUA_REGISTRYINDEX);
  net::submit(job);
  job = nullptr;
  return 0;
}

static int ping(lua_State* L) {
  live(L);
  const char* host = luaL_checkstring(L, 1);
  luaL_checktype(L, 2, LUA_TFUNCTION);
  net::Job*& job = box<net::Job>(L);
  job = new net::Job;
  job->ping = true;
  job->url = host;
  job->session = session;
  lua_pushvalue(L, 2);
  job->ref = luaL_ref(L, LUA_REGISTRYINDEX);
  net::submit(job);
  job = nullptr;
  return 0;
}

// ---- a connection that sends lines of text, one per plugin

constexpr size_t MAX_LINE = 8 * 1024;
static struct { int fd = -1, opened = LUA_NOREF, line = LUA_NOREF, closed = LUA_NOREF; String in; } tcp;

static void hangUp() {
  if (tcp.fd >= 0) ::close(tcp.fd);
  tcp.fd = -1;
  release(tcp.in);
}

static void lost(const char* why) {
  hangUp();
  callback(tcp.closed, [=](lua_State* L) {
    lua_pushstring(L, why);
    return 1;
  });
}

static int tcpConnect(lua_State* L) {
  live(L);
  const char* host = luaL_checkstring(L, 1);
  int port = luaL_checkinteger(L, 2);
  luaL_argcheck(L, port > 0 && port < 65536, 2, "not a port");
  luaL_checktype(L, 3, LUA_TTABLE);
  hangUp();
  int* refs[] = {&tcp.opened, &tcp.line, &tcp.closed};
  const char* names[] = {"on_open", "on_line", "on_close"};
  for (int i = 0; i < 3; i++) {
    luaL_unref(L, LUA_REGISTRYINDEX, *refs[i]);
    *refs[i] = LUA_NOREF;
    if (lua_getfield(L, 3, names[i]) != LUA_TFUNCTION) luaL_error(L, "%s must be a function", names[i]);
    *refs[i] = luaL_ref(L, LUA_REGISTRYINDEX);
  }
  net::Job*& job = box<net::Job>(L);
  job = new net::Job;
  job->url = host;
  job->port = port;
  job->status = -1;
  job->session = session;
  net::submit(job);
  job = nullptr;
  return 0;
}

static int tcpSend(lua_State* L) {
  size_t n;
  const char* s = luaL_checklstring(L, 1, &n);
  // ponytail: a full send buffer counts as a lost connection; queue the rest if a plugin ever sends more than a few KB.
  lua_pushboolean(L, tcp.fd >= 0 && send(tcp.fd, s, n, MSG_DONTWAIT) == (int)n);
  return 1;
}

static int tcpClose(lua_State*) {
  hangUp();
  return 0;
}

static void readLines() {
  char buf[512];
  for (int i = 0; i < 16 && tcp.fd >= 0; i++) {
    int n = recv(tcp.fd, buf, sizeof buf, MSG_DONTWAIT);
    if (n < 0 && (errno == EAGAIN || errno == EWOULDBLOCK)) return;
    if (n <= 0) return lost("The other side ended the connection");
    if (tcp.in.length() + n > MAX_LINE || !tcp.in.concat(buf, n)) return lost("A line is too long");
    for (int end; tcp.fd >= 0 && (end = tcp.in.indexOf('\n')) >= 0;) {
      String one = tcp.in.substring(0, end);
      tcp.in.remove(0, end + 1);
      callback(tcp.line, [&](lua_State* L) {
        lua_pushlstring(L, one.c_str(), one.length());
        return 1;
      });
    }
  }
}

// ---- hashing

static int sha256(lua_State* L) {
  size_t n;
  const char* s = luaL_checklstring(L, 1, &n);
  uint8_t out[32];
  mbedtls_sha256_ret((const uint8_t*)s, n, out, 0);
  lua_pushlstring(L, (const char*)out, sizeof out);
  return 1;
}

static int onShare = LUA_NOREF;

static int minerStart(lua_State* L) {
  live(L);
  size_t n;
  const char* header = luaL_checklstring(L, 1, &n);
  luaL_argcheck(L, n == 80, 1, "a block header has 80 bytes");
  double difficulty = luaL_checknumber(L, 2);
  luaL_argcheck(L, difficulty > 0, 2, "must be above 0");
  luaL_checktype(L, 3, LUA_TFUNCTION);
  luaL_unref(L, LUA_REGISTRYINDEX, onShare);
  lua_pushvalue(L, 3);
  onShare = luaL_ref(L, LUA_REGISTRYINDEX);
  miner::start((const uint8_t*)header, difficulty);
  return 0;
}

static int minerStop(lua_State*) {
  miner::stop();
  return 0;
}

static int minerStats(lua_State* L) {
  lua_pushinteger(L, miner::kiloHashes());
  lua_pushnumber(L, miner::best());
  return 2;
}

void poll() {
  if (!cur) return;
  readLines();
  miner::Share s;
  while (cur && miner::take(s))
    callback(onShare, [&](lua_State* L) {
      lua_pushinteger(L, (lua_Integer)s.nonce);
      lua_pushnumber(L, s.difficulty);
      return 2;
    });
}

void deliver(net::Job& job) {
  if (!cur || job.session != session) return;
  if (job.port) {
    if (job.status < 0) return lost("Could not connect");
    hangUp();
    tcp.fd = job.status;
    job.status = -1;
    return callback(tcp.opened, [](lua_State*) { return 0; });
  }
  callback(job.ref, [&](lua_State* L) {
    luaL_unref(L, LUA_REGISTRYINDEX, job.ref);
    if (job.ping) {
      job.status < 0 ? lua_pushnil(L) : lua_pushinteger(L, job.status);
      return 1;
    }
    lua_pushinteger(L, job.status);
    lua_pushlstring(L, job.result.c_str(), job.result.length());
    return 2;
  });
}

// ---- the rest

static int log(lua_State* L) {
  int n = lua_gettop(L);
  luaL_Buffer b;
  luaL_buffinit(L, &b);
  for (int i = 1; i <= n; i++) {
    if (i > 1) luaL_addchar(&b, ' ');
    luaL_tolstring(L, i, nullptr);
    luaL_addvalue(&b);
  }
  luaL_pushresult(&b);
  logLine("%s", lua_tostring(L, -1));
  return 0;
}

static int uiClear(lua_State* L) {
  live(L);
  lv_obj_clean(root);
  return 0;
}

static int uiToast(lua_State* L) {
  live(L);
  shell::toast(luaL_checkstring(L, 1));
  return 0;
}

static int wifiConnected(lua_State* L) {
  lua_pushboolean(L, WiFi.isConnected());
  return 1;
}

static int wifiIp(lua_State* L) {
  char ip[16];
  IPAddress a = WiFi.localIP();
  snprintf(ip, sizeof ip, "%u.%u.%u.%u", a[0], a[1], a[2], a[3]);
  lua_pushstring(L, ip);
  return 1;
}

static void metatable(lua_State* L, const char* name, const luaL_Reg* methods) {
  luaL_newmetatable(L, name);
  lua_pushvalue(L, -1);
  lua_setfield(L, -2, "__index");
  luaL_setfuncs(L, methods, 0);
  lua_pop(L, 1);
}

static int openUi(lua_State* L) {
  static const luaL_Reg ui[] = {{"label", create<LABEL>}, {"button", create<BUTTON>}, {"tile", create<TILE>}, {"switch", create<SWITCH>},
                                {"slider", create<SLIDER>}, {"bar", create<BAR>}, {"gauge", create<GAUGE>}, {"chart", create<CHART>},
                                {"grid", create<GRID>}, {"clear", uiClear}, {"toast", uiToast}, {nullptr, nullptr}};
  static const luaL_Reg widget[] = {{"set", widgetSet}, {"push", widgetPush}, {nullptr, nullptr}};
  metatable(L, "widget", widget);
  luaL_newlib(L, ui);
  lua_pushinteger(L, display::width());
  lua_setfield(L, -2, "width");
  lua_pushinteger(L, display::height() - shell::BAR);
  lua_setfield(L, -2, "height");
  return 1;
}

static int openTimer(lua_State* L) {
  static const luaL_Reg timer[] = {{"stop", timerStop}, {nullptr, nullptr}};
  static const luaL_Reg lib[] = {{"every", timerNew<false>}, {"after", timerNew<true>}, {"ms", timerMs}, {nullptr, nullptr}};
  metatable(L, "timer", timer);
  luaL_newlib(L, lib);
  return 1;
}

static int openOs(lua_State* L) {
  luaL_requiref(L, "_os", luaopen_os, 0);
  lua_newtable(L);
  for (const char* n : {"date", "time", "clock"}) lua_getfield(L, -2, n), lua_setfield(L, -2, n);
  return 1;
}

template <const luaL_Reg* LIB>
static int openLib(lua_State* L) {
  lua_newtable(L);
  luaL_setfuncs(L, LIB, 0);
  return 1;
}
extern const luaL_Reg httpLib[] = {{"get", httpCall<false>}, {"post", httpCall<true>}, {nullptr, nullptr}};
extern const luaL_Reg tcpLib[] = {{"connect", tcpConnect}, {"send", tcpSend}, {"close", tcpClose}, {nullptr, nullptr}};
extern const luaL_Reg minerLib[] = {{"start", minerStart}, {"stop", minerStop}, {"stats", minerStats}, {nullptr, nullptr}};
extern const luaL_Reg jsonLib[] = {{"encode", jsonEncode}, {"decode", jsonDecode}, {nullptr, nullptr}};
extern const luaL_Reg wifiLib[] = {{"connected", wifiConnected}, {"ip", wifiIp}, {nullptr, nullptr}};

// The __index of the global table: a library takes memory from the first use on. A small plugin needs 7 KB this way, 11 KB with all of them.
static int openGlobal(lua_State* L) {
  static const luaL_Reg libs[] = {
      {LUA_TABLIBNAME, luaopen_table}, {LUA_MATHLIBNAME, luaopen_math}, {LUA_UTF8LIBNAME, luaopen_utf8}, {LUA_COLIBNAME, luaopen_coroutine},
      {"os", openOs}, {"ui", openUi}, {"timer", openTimer}, {"http", openLib<httpLib>}, {"tcp", openLib<tcpLib>},
      {"miner", openLib<minerLib>}, {"json", openLib<jsonLib>}, {"wifi", openLib<wifiLib>}};
  const char* name = lua_type(L, 2) == LUA_TSTRING ? lua_tostring(L, 2) : "";
  for (auto& l : libs) {
    if (strcmp(l.name, name)) continue;
    lua_pushcfunction(L, l.func);
    lua_call(L, 0, 1);
    lua_pushvalue(L, 2);
    lua_pushvalue(L, -2);
    lua_rawset(L, 1);
    return 1;
  }
  return 0;
}

void install(lua_State* L) {
  luaL_requiref(L, LUA_GNAME, luaopen_base, 1);
  luaL_requiref(L, LUA_STRLIBNAME, luaopen_string, 1);  // also gives strings their methods
  // No file access: other plugins' tokens are on the same filesystem. No load(): it accepts unchecked bytecode.
  for (const char* n : {"dofile", "loadfile", "load"}) lua_pushnil(L), lua_setglobal(L, n);
  lua_register(L, "ping", ping);
  lua_register(L, "sha256", sha256);
  lua_register(L, "log", log);
  lua_register(L, "print", log);
  lua_pushglobaltable(L);
  lua_newtable(L);
  lua_pushcfunction(L, openGlobal);
  lua_setfield(L, -2, "__index");
  lua_setmetatable(L, -2);
  lua_settop(L, 0);
}

void attach(Sandbox* s, uint32_t id, lv_obj_t* r) {
  cur = s, session = id, root = r;
  net::serve(id);
  failed = false;
}

void detach() {
  hangUp();
  miner::stop();
  tcp.opened = tcp.line = tcp.closed = onShare = LUA_NOREF;  // they go with the Lua state
  deleteTimers();
  if (root) lv_obj_clean(root);  // delete events still need the Lua state
  cur = nullptr, root = nullptr;
  net::serve(0);
}

bool takeError(String& out) {
  if (!failed) return false;
  failed = false;
  out = failure;
  return true;
}
}
