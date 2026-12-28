// Copyright (C) 2026 RayvenClaw. Additional permission: see LICENSE-EXCEPTION.
// SPDX-License-Identifier: GPL-3.0-only WITH AdditionRef-CYD-M-exception
#include "hub.h"

#include <ArduinoJson.h>
#include <Preferences.h>
#include <Update.h>
#include <WiFi.h>
#include <esp_http_client.h>
#include <esp_task_wdt.h>
#include <esp_websocket_client.h>
#include <mbedtls/ecdsa.h>
#include <mbedtls/sha256.h>
#include <memory>
#include <new>
#include "api.h"
#include "plugins.h"
#include "shell.h"

extern "C" esp_err_t esp_crt_bundle_attach(void* conf);
// The WebSocket client cannot use the certificate bundle, so it gets Let's Encrypt and Google Trust Services.
extern const char roots[] asm("_binary_src_certs_roots_pem_start");

namespace hub {
static String address, token, headers, wsUrl, pullPath;
static char code[7];
// P-256: the curve TLS already brings along. The private key never leaves the display.
static struct { uint8_t secret[32], shared[33]; } key;
static esp_websocket_client_handle_t client;
static volatile bool changed;
static volatile uint32_t closed;  // when the other side ended the connection in an orderly way
enum Phase { OFFLINE, PENDING, READY };
static volatile Phase phase;
static bool awaited;  // the hub installed this version and has not heard from it yet

const String& url() { return address; }

String status() {
  if (!address.length()) return "No hub";
  if (phase == READY) return "Connected";
  if (phase == PENDING) return String("Waiting for approval, code ") + code;
  return "Not connected";
}

static int random(void*, unsigned char* out, size_t n) {
  esp_fill_random(out, n);
  return 0;
}

static bool loadKey() {
  Preferences p;
  p.begin("cydm", false);
  if (p.getBytes("key", &key, sizeof key) == sizeof key) return true;
  mbedtls_ecp_keypair k;
  mbedtls_ecp_keypair_init(&k);
  size_t n = 0;
  bool ok = !mbedtls_ecp_gen_key(MBEDTLS_ECP_DP_SECP256R1, &k, random, nullptr) &&
            !mbedtls_mpi_write_binary(&k.d, key.secret, sizeof key.secret) &&
            !mbedtls_ecp_point_write_binary(&k.grp, &k.Q, MBEDTLS_ECP_PF_COMPRESSED, &n, key.shared, sizeof key.shared) &&
            p.putBytes("key", &key, sizeof key) == sizeof key;
  mbedtls_ecp_keypair_free(&k);
  return ok;
}

static bool sign(const String& text, uint8_t (&out)[64]) {
  uint8_t hash[32];
  mbedtls_sha256_ret((const uint8_t*)text.c_str(), text.length(), hash, 0);
  mbedtls_ecp_group g;
  mbedtls_mpi d, r, s;
  mbedtls_ecp_group_init(&g);
  mbedtls_mpi_init(&d), mbedtls_mpi_init(&r), mbedtls_mpi_init(&s);
  bool ok = !mbedtls_ecp_group_load(&g, MBEDTLS_ECP_DP_SECP256R1) && !mbedtls_mpi_read_binary(&d, key.secret, sizeof key.secret) &&
            !mbedtls_ecdsa_sign(&g, &r, &s, &d, hash, sizeof hash, random, nullptr) && !mbedtls_mpi_write_binary(&r, out, 32) &&
            !mbedtls_mpi_write_binary(&s, out + 32, 32);
  mbedtls_mpi_free(&d), mbedtls_mpi_free(&r), mbedtls_mpi_free(&s);
  mbedtls_ecp_group_free(&g);
  return ok;
}

// The hub sends a new random number for every connection, so a recorded answer is worthless.
static void prove(const String& nonce) {
  uint8_t sig[64];
  if (!sign("CYDM-HUB-1\n" + deviceId() + "\n" + nonce, sig)) return;
  JsonDocument d;
  d["proof"] = hex(sig, sizeof sig);
  d["name"] = device.name;
  String out;
  serializeJson(d, out);
  esp_websocket_client_send_text(client, out.c_str(), out.length(), pdMS_TO_TICKS(10000));
  // Shown on both sides. It depends on the number too, so nobody can prepare a key with a matching code.
  String both = hex(key.shared, sizeof key.shared) + nonce;
  String hash = sha256Hex(both.c_str(), both.length());
  hash.toUpperCase();
  strlcpy(code, hash.c_str(), sizeof code);
}

struct SocketResponse : api::Response {
  int id;
  bool ok = true;
  explicit SocketResponse(int id) : id(id) {}
  void send(const JsonDocument& d) {
    char buf[160];
    size_t n = serializeJson(d, buf);
    ok = ok && esp_websocket_client_send_text(client, buf, n, pdMS_TO_TICKS(10000)) >= 0;
  }
  void begin(int status, const char* type) override {
    JsonDocument d;
    d["id"] = id;
    d["status"] = status;
    d["type"] = type;
    send(d);
  }
  bool write(const char* data, size_t n) override {
    return ok = ok && (!n || esp_websocket_client_send_bin(client, data, n, pdMS_TO_TICKS(10000)) >= 0);
  }
  void finish() {
    JsonDocument d;
    d["id"] = id;
    d["end"] = true;
    send(d);
  }
};

// One message is a line of JSON, for requests followed by the raw body.
static void onMessage(char* msg, size_t len) {
  char* eol = (char*)memchr(msg, '\n', len);
  JsonDocument d;
  if (!eol || deserializeJson(d, msg, eol - msg)) return;
  if (d["nonce"].is<const char*>()) return prove(d["nonce"].as<String>());
  if (d["hello"].is<const char*>()) {
    phase = d["hello"] == "ready" ? READY : PENDING;
    logLine("Hub: %s", status().c_str());
    return;
  }
  if (phase != READY) return;
  String method = d["method"] | "";
  api::Request q;
  q.method = method == "POST" ? api::Request::POST : method == "DELETE" ? api::Request::DELETE : api::Request::GET;
  q.path = d["path"] | "";
  q.query = d["query"] | "";
  q.body = eol + 1;
  q.length = len - (eol + 1 - msg);
  SocketResponse r(d["id"] | 0);
  if (q.length > api::MAX_BODY) r.text(413, "The limit is 32 KB");
  else api::handle(q, r);
  r.finish();
}

static void onEvent(void*, esp_event_base_t, int32_t event, void* data) {
  static std::unique_ptr<char, decltype(&free)> msg(nullptr, free);
  auto* e = (esp_websocket_event_data_t*)data;
  if (event == WEBSOCKET_EVENT_DISCONNECTED || event == WEBSOCKET_EVENT_CLOSED) {
    if (phase != OFFLINE) logLine("Hub: connection lost");
    phase = OFFLINE;
    msg.reset();
  }
  // The client reconnects after a failure, but takes this for the end and stops.
  if (event == WEBSOCKET_EVENT_CLOSED) closed = millis() | 1;
  if (event != WEBSOCKET_EVENT_DATA || e->op_code != 2) return;
  size_t total = e->payload_len;
  if (e->payload_offset == 0) {
    msg.reset(total <= api::MAX_BODY + 1024 ? (char*)malloc(total + 1) : nullptr);
    if (!msg) logLine("Hub: no memory for a message of %u bytes", (unsigned)total);
  }
  if (!msg || e->payload_offset + e->data_len > total) return;
  memcpy(msg.get() + e->payload_offset, e->data_ptr, e->data_len);
  if ((size_t)(e->payload_offset + e->data_len) < total) return;
  msg.get()[total] = 0;
  onMessage(msg.get(), total);
  msg.reset();
}

static void disconnect() {
  if (!client) return;
  esp_websocket_client_stop(client);
  esp_websocket_client_destroy(client);
  client = nullptr;
  closed = 0;
  phase = OFFLINE;
}

static void connect() {
  static bool ready;
  if (!ready && !(ready = loadKey())) return;
  bool tls = address.startsWith("https://");
  wsUrl = (tls ? "wss://" : "ws://") + address.substring(tls ? 8 : 7) + "/device/ws";
  headers = "X-CYDM-Id: " + deviceId() + "\r\nX-CYDM-Key: " + hex(key.shared, sizeof key.shared) + "\r\n";
  if (token.length()) headers += "X-CYDM-Token: " + token + "\r\n";
  esp_websocket_client_config_t c = {};
  c.uri = wsUrl.c_str();
  c.headers = headers.c_str();
  c.task_stack = 8 * 1024;
  c.buffer_size = 1460;  // one TCP segment
  c.ping_interval_sec = 15;
  c.pingpong_timeout_sec = 45;
  if (tls) c.cert_pem = roots;
  client = esp_websocket_client_init(&c);
  if (!client) return;
  esp_websocket_register_events(client, WEBSOCKET_EVENT_ANY, onEvent, nullptr);
  esp_websocket_client_start(client);
}

String configure(const String& in) {
  String u = in;
  u.trim();
  while (u.endsWith("/")) u.remove(u.length() - 1);
  if (u.length() && !u.startsWith("http://") && !u.startsWith("https://")) u = "http://" + u;
  if (u.length() > 120 || u.indexOf(' ') >= 0) return "Not a valid hub address";
  if (u == address) return "";
  address = u;
  token = "";
  Preferences p;
  p.begin("cydm", false);
  p.putString("huburl", address);
  p.remove("hubtoken");
  p.end();
  changed = true;
  return "";
}

String pull(const String& path) {
  if (!address.length()) return "No hub";
  if (!path.startsWith("/device/firmware/") || path.length() > 100) return "Not a firmware path";
  pullPath = path;
  return "";
}

// One connection of a download, from byte `done` on. Returns an error that trying again cannot fix.
static String fetch(esp_http_client_handle_t h, int& done, int& size, uint8_t* buf) {
  if (done) esp_http_client_set_header(h, "Range", ("bytes=" + String(done) + "-").c_str());
  if (esp_http_client_open(h, 0) != ESP_OK) return "";
  int length = esp_http_client_fetch_headers(h);
  int code = esp_http_client_get_status_code(h);
  if (length <= 0 || code >= 500) return "";
  if (code != (done ? 206 : 200) || (done && done + length != size)) return "the hub answered " + String(code);
  if (!done && !Update.begin(size = length)) return Update.errorString();
  static int shown;
  if (!done) shown = -1;
  while (done < size) {
    int n = esp_http_client_read(h, (char*)buf, min(size - done, 4096));
    if (n <= 0) return "";
    if (Update.write(buf, n) != (size_t)n) return Update.errorString();
    done += n;
    esp_task_wdt_reset();
    int percent = (int64_t)done * 100 / size / 5 * 5;
    if (percent != shown) {
      shown = percent;
      AppLock lock;
      shell::installing(percent);
    }
  }
  return "";
}

static String install(const String& path) {
  String u = address + path;
  esp_http_client_config_t c = {};
  c.url = u.c_str();
  c.timeout_ms = 20000;
  c.buffer_size = 2048;
  c.crt_bundle_attach = esp_crt_bundle_attach;
  c.disable_auto_redirect = true;
  std::unique_ptr<esp_http_client, decltype(&esp_http_client_cleanup)> h(esp_http_client_init(&c), esp_http_client_cleanup);
  std::unique_ptr<uint8_t[]> buf(new (std::nothrow) uint8_t[4096]);
  if (!h || !buf) return "out of memory";
  int done = 0, size = 0;
  String err;
  // Weak Wi-Fi or a restarting hub interrupts a download; it goes on where it stopped.
  for (uint32_t progress = millis(); !err.length() && (!size || done < size);) {
    int before = done;
    err = fetch(h.get(), done, size, buf.get());
    esp_http_client_close(h.get());
    esp_task_wdt_reset();
    if (done > before) progress = millis();
    if (err.length() || (size && done == size)) break;
    if (millis() - progress > 60000) err = done ? "the download was interrupted" : "the hub did not answer";
    else delay(2000);
  }
  if (err.length()) {
    Update.abort();
    return err;
  }
  return Update.end() ? "" : Update.errorString();
}

void begin() {
  Preferences p;
  p.begin("cydm", true);
  if (p.isKey("huburl")) address = p.getString("huburl");
  awaited = p.isKey("pulled");
  if (p.isKey("hubtoken")) token = p.getString("hubtoken");  // how firmware 1.1 logged in
  p.end();
}

bool reachable() { return !awaited || phase == READY || !address.length(); }

void confirmed() {
  if (!awaited) return;
  awaited = false;
  Preferences p;
  p.begin("cydm", false);
  p.remove("pulled");
}

void loop() {
  static bool installed;
  if (installed) return;  // about to restart; reconnecting now would look like a failed update
  // Once this version is confirmed there is no way back to one that needs the token.
  if (token.length() && phase == READY && millis() > 90000) {
    token = "";
    Preferences p;
    p.begin("cydm", false);
    p.remove("hubtoken");
  }
  if (changed || (closed && millis() - closed > 10000)) {
    changed = false;
    disconnect();
  }
  if (pullPath.length()) {
    String path;
    {
      AppLock lock;
      path = pullPath;
      pullPath = "";
      plugins::suspend();
    }
    delay(300);    // lets the answer to the hub leave
    disconnect();  // its memory is needed for the download
    logLine("Installing an update from the hub");
    String err = install(path);
    if (!err.length()) {
      Preferences p;
      p.begin("cydm", false);
      p.putBool("pulled", true);
      installed = true;
      restartSoon();
      return;
    }
    logLine("Update not installed: %s", err.c_str());
    AppLock lock;
    plugins::request(plugins::active());
  }
  if (!client && address.length() && WiFi.isConnected()) connect();
}
}
