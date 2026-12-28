// Copyright (C) 2026 RayvenClaw. Additional permission: see LICENSE-EXCEPTION.
// SPDX-License-Identifier: GPL-3.0-only WITH AdditionRef-CYD-M-exception
#pragma once
#include <ArduinoJson.h>
#include "app.h"

struct lua_State;

namespace plugins {
struct Plugin {
  String id, hash, name, version, description, error;
  String settings;  // the form as JSON text; parsed it would take several times the memory
};
void begin();
void loop();
const std::vector<Plugin>& all();
const String& active();

// Return an empty string on success, otherwise what went wrong.
String save(const String& id, const char* src, size_t len);
// A file too large for one message comes in parts, then install() checks the whole and puts it in place.
String receive(const String& id, size_t at, const char* data, size_t len);
String install(const String& id, size_t size);
String remove(const String& id);
String configure(const String& id, JsonObjectConst values);

bool validId(const String& id);
String path(const String& id);
JsonDocument schema(const Plugin& p);
// Defaults overlaid with the saved settings. False if those cannot be read right now.
bool values(const Plugin& p, JsonObject out);

// Starting and stopping happens in the main loop, never inside a callback of the running plugin.
void request(const String& id);  // empty = launcher
bool pending();
uint32_t revision();  // changes with anything /api/state says about the plugins
void suspend();  // stops the plugin but keeps it as the one to start next
}
