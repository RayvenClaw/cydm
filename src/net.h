// Copyright (C) 2026 RayvenClaw. Additional permission: see LICENSE-EXCEPTION.
// SPDX-License-Identifier: GPL-3.0-only WITH AdditionRef-CYD-M-exception
#pragma once
#include <WString.h>
#include <functional>
#include <string>
#include <utility>
#include <vector>

namespace net {
struct Job {
  bool ping = false;
  bool post = false;
  int port = 0;  // set for a plain connection to `url`; status is then the socket, and deliver() takes it over
  std::string url;  // host name for a ping
  std::vector<std::pair<std::string, std::string>> headers;
  std::string body;
  std::string ca;  // PEM; trusted instead of the public certificate authorities
  uint32_t session = 0;  // plugin run that asked; stale results are dropped
  int ref = 0;
  const char* failed = nullptr;  // why the response could not be kept
  int status = 0;  // HTTP status, or ping time in ms (-1 = lost)
  String result;
  ~Job();
};
void begin();
void submit(Job* job);  // takes ownership
void serve(uint32_t session);  // drops what other sessions are still waiting to read, but not what they send
// Waits until requests of a stopped plugin have ended and given back their memory.
void settle();
void poll(const std::function<void(Job&)>& done);
}
