// Copyright (C) 2026 RayvenClaw. Additional permission: see LICENSE-EXCEPTION.
// SPDX-License-Identifier: GPL-3.0-only WITH AdditionRef-CYD-M-exception
#pragma once
extern "C" {
#include "lua/lauxlib.h"
#include "lua/lua.h"
#include "lua/lualib.h"
}
#include <ArduinoJson.h>
#include <functional>
#include "app.h"
#include "net.h"

namespace luaapi {
struct Sandbox {
  lua_State* L = nullptr;
  size_t used = 0;
  uint32_t deadline = 0;
};
bool open(Sandbox& s);
void close(Sandbox& s);
// Runs fn in protected mode. fn may raise Lua errors, so it must not own C++ objects.
bool run(Sandbox& s, String& error, const std::function<void(lua_State*)>& fn);
void pushJson(lua_State* L, JsonVariantConst v);

// The running plugin: installs ui, timer, http, tcp, json, ping, sha256, miner, log and wifi.
void install(lua_State* L);
void attach(Sandbox* s, uint32_t session, lv_obj_t* root);
void detach();
void deliver(net::Job& job);
void poll();  // what arrived on the connection and from the miner
bool takeError(String& out);
}
