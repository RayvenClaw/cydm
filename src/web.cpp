// Copyright (C) 2026 RayvenClaw. Additional permission: see LICENSE-EXCEPTION.
// SPDX-License-Identifier: GPL-3.0-only WITH AdditionRef-CYD-M-exception
#include "web.h"

#include <Update.h>
#include <base64.h>
#include <esp_http_server.h>
#include <memory>
#include "api.h"
#include "plugins.h"
#include "shell.h"

extern const char indexHtml[] asm("_binary_web_index_html_gz_start");
extern const char indexEnd[] asm("_binary_web_index_html_gz_end");

namespace web {
static String expected;

static const char* statusLine(int code) {
  switch (code) {
    case 200: return "200 OK";
    case 400: return "400 Bad Request";
    case 401: return "401 Unauthorized";
    case 403: return "403 Forbidden";
    case 404: return "404 Not Found";
    case 413: return "413 Payload Too Large";
    default: return "503 Service Unavailable";
  }
}

struct HttpResponse : api::Response {
  httpd_req_t* r;
  bool ok = true;
  explicit HttpResponse(httpd_req_t* r) : r(r) {}
  void begin(int status, const char* type) override {
    httpd_resp_set_status(r, statusLine(status));
    httpd_resp_set_type(r, type);
    httpd_resp_set_hdr(r, "Cache-Control", "no-store");
  }
  // An empty chunk would end the response early.
  bool write(const char* data, size_t n) override { return ok = ok && (!n || httpd_resp_send_chunk(r, data, n) == ESP_OK); }
  esp_err_t finish() { return ok ? httpd_resp_send_chunk(r, nullptr, 0) : ESP_FAIL; }
};

static esp_err_t reply(httpd_req_t* r, int status, const String& text) {
  httpd_resp_set_status(r, statusLine(status));
  httpd_resp_set_type(r, "text/plain; charset=utf-8");
  return httpd_resp_send(r, text.c_str(), text.length());
}

static String header(httpd_req_t* r, const char* name) {
  char buf[128];
  return httpd_req_get_hdr_value_str(r, name, buf, sizeof buf) == ESP_OK ? buf : "";
}

using Body = std::unique_ptr<char, decltype(&free)>;
static Body body(httpd_req_t* r) {
  Body b((char*)malloc(r->content_len + 1), free);
  size_t got = 0;
  while (b && got < r->content_len) {
    int n = httpd_req_recv(r, b.get() + got, r->content_len - got);
    if (n <= 0) return Body(nullptr, free);
    got += n;
  }
  if (b) b.get()[got] = 0;
  return b;
}

static esp_err_t updateFailed(httpd_req_t* r, const String& why) {
  logLine("Update not installed: %s", why.c_str());
  AppLock lock;
  plugins::request(plugins::active());
  return reply(r, 400, "Not installed: " + why);
}

static esp_err_t update(httpd_req_t* r) {
  {
    AppLock lock;
    plugins::suspend();
    shell::installing();
  }
  logLine("Installing an update, %u KB", (unsigned)r->content_len / 1024);
  if (!Update.begin(r->content_len)) return updateFailed(r, Update.errorString());
  std::unique_ptr<uint8_t[]> buf(new uint8_t[2048]);
  int silent = 0;
  for (size_t left = r->content_len; left;) {
    int n = httpd_req_recv(r, (char*)buf.get(), min(left, (size_t)2048));
    if (n == HTTPD_SOCK_ERR_TIMEOUT && ++silent < 3) continue;  // 10 s each
    if (n <= 0 || Update.write(buf.get(), n) != (size_t)n) {
      String why = n <= 0 ? "the upload was interrupted" : Update.errorString();
      Update.abort();
      return updateFailed(r, why);
    }
    left -= n;
    silent = 0;
  }
  if (!Update.end()) return updateFailed(r, Update.errorString());
  restartSoon();
  return reply(r, 200, "ok");
}

static esp_err_t dispatch(httpd_req_t* r) {
  if (header(r, "Authorization") != expected) {
    httpd_resp_set_hdr(r, "WWW-Authenticate", "Basic realm=\"CYD-M\"");
    delay(300);
    return reply(r, 401, "User admin, password: see Settings on the display");
  }
  // Browsers attach the login to cross-site requests too, but cannot add this header to them.
  if (r->method != HTTP_GET && header(r, "X-CYDM") != "1") return reply(r, 403, "X-CYDM header missing");

  api::Request q;
  q.method = r->method == HTTP_GET ? api::Request::GET : r->method == HTTP_POST ? api::Request::POST : api::Request::DELETE;
  const char* mark = strchr(r->uri, '?');
  q.path = mark ? String(r->uri).substring(0, mark - r->uri) : String(r->uri);
  if (mark) q.query = mark + 1;

  if (r->method == HTTP_GET && q.path == "/") {
    httpd_resp_set_type(r, "text/html; charset=utf-8");
    httpd_resp_set_hdr(r, "Cache-Control", "no-cache");
    httpd_resp_set_hdr(r, "X-Frame-Options", "DENY");
    httpd_resp_set_hdr(r, "Content-Encoding", "gzip");
    return httpd_resp_send(r, indexHtml, indexEnd - indexHtml);
  }
  if (r->method == HTTP_POST && q.path == "/api/update") return update(r);
  if (r->content_len > api::MAX_BODY) return reply(r, 413, "The limit is 32 KB");
  Body b = body(r);
  if (!b) return reply(r, 503, "Out of memory, or the upload was interrupted");
  q.body = b.get();
  q.length = r->content_len;
  HttpResponse out(r);
  api::handle(q, out);
  return out.finish();
}

void begin() {
  expected = "Basic " + base64::encode("admin:" + webPassword());
  httpd_config_t c = HTTPD_DEFAULT_CONFIG();
  c.stack_size = 8 * 1024;
  c.max_open_sockets = 5;
  c.lru_purge_enable = true;
  c.recv_wait_timeout = 10;
  c.uri_match_fn = httpd_uri_match_wildcard;
  httpd_handle_t s;
  if (httpd_start(&s, &c) != ESP_OK) return logLine("The web server did not start");
  for (httpd_method_t m : {HTTP_GET, HTTP_POST, HTTP_DELETE}) {
    httpd_uri_t u = {};
    u.uri = "/*";
    u.method = m;
    u.handler = dispatch;
    httpd_register_uri_handler(s, &u);
  }
}
}
