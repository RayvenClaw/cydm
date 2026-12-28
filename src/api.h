// Copyright (C) 2026 RayvenClaw. Additional permission: see LICENSE-EXCEPTION.
// SPDX-License-Identifier: GPL-3.0-only WITH AdditionRef-CYD-M-exception
#pragma once
#include "app.h"

// The management API. The web GUI reaches it over HTTP, the hub through its WebSocket.
namespace api {
constexpr size_t MAX_BODY = 32 * 1024;
struct Request {
  enum Method { GET, POST, DELETE } method;
  String path, query;
  const char* body;  // zero-terminated
  size_t length;
};
struct Response {
  virtual ~Response() {}
  virtual void begin(int status, const char* type) = 0;
  virtual bool write(const char* data, size_t n) = 0;
  void text(int status, const String& s) {
    begin(status, "text/plain; charset=utf-8");
    write(s.c_str(), s.length());
  }
};
void handle(const Request& q, Response& r);
}
