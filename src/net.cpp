// Copyright (C) 2026 RayvenClaw. Additional permission: see LICENSE-EXCEPTION.
// SPDX-License-Identifier: GPL-3.0-only WITH AdditionRef-CYD-M-exception
#include "net.h"

#include <Arduino.h>
#include <esp_http_client.h>
#include <esp_tls.h>
#include <lwip/netdb.h>
#include <lwip/priv/tcp_priv.h>
#include <lwip/sockets.h>
#include <lwip/tcpip.h>
#include <mbedtls/net_sockets.h>
#include <mbedtls/ssl.h>
#include <ping/ping_sock.h>
#include "app.h"

// Declared here because an Arduino library ships a different esp_crt_bundle.h under the same name.
extern "C" esp_err_t esp_crt_bundle_attach(void* conf);

namespace net {
// ponytail: responses live in RAM twice (here and in Lua); stream to flash if a plugin needs more.
constexpr size_t MAX_RESPONSE = 24 * 1024;
constexpr uint32_t MAX_TIME = 30000;  // for one request; the client itself only limits each silence
// A handshake that runs out of memory also breaks every other connection, so it is not started.
constexpr size_t TLS_MEMORY = 64 * 1024, TLS_BLOCK = 17 * 1024;
static QueueHandle_t todo, finished;
static uint32_t started;
static volatile uint32_t served;

static volatile bool busy;

void serve(uint32_t session) {
  served = session;
  Job* none = nullptr;
  busy = true;
  xQueueSend(todo, &none, 0);  // the next plugin needs the memory of a connection kept open for this one
}

void settle() {
  for (uint32_t start = millis(); (busy || uxQueueMessagesWaiting(todo)) && millis() - start < 6000;) delay(10);
}

static bool unwanted(const Job* job) { return !job->post && job->session != served; }

// A TLS handshake takes 1 to 5 s, so the connection of a GET stays open for the next one to the same server.
constexpr uint32_t LINGER = 3000;
constexpr size_t LINGER_MEMORY = 24 * 1024;  // plus four times the response, for the plugin that decodes it
static struct {
  esp_http_client_handle_t h;
  std::string server, ca;  // the client only points to the certificate
  std::vector<std::pair<std::string, std::string>> headers;
  Job* job;
  bool any;        // offer all kinds of encryption, not just the fast ones
  bool connected;  // to the first server at least: a request may have been sent
  bool refused;    // the server has nothing in common with what was offered
} open;

// Checking a chain of P-384 certificates takes this chip 5 s, one of RSA certificates 1 s. Many servers have both and
// send what the client offers, so RSA alone is offered first. A server without it refuses within 0.1 s.
static esp_err_t secure(void* conf) {
  static const int rsa[] = {MBEDTLS_TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256, MBEDTLS_TLS_ECDHE_RSA_WITH_AES_256_GCM_SHA384, 0};
  static const mbedtls_ecp_group_id curves[] = {MBEDTLS_ECP_DP_CURVE25519, MBEDTLS_ECP_DP_SECP256R1, MBEDTLS_ECP_DP_SECP384R1,
                                                MBEDTLS_ECP_DP_SECP521R1, MBEDTLS_ECP_DP_NONE};
  auto c = (mbedtls_ssl_config*)conf;
  if (!open.any) mbedtls_ssl_conf_ciphersuites(c, rsa);
  mbedtls_ssl_conf_curves(c, curves);  // the fast ones first
  return esp_crt_bundle_attach(conf);
}

static esp_err_t onHttp(esp_http_client_event_t* e) {
  if (e->event_id == HTTP_EVENT_ON_CONNECTED) open.connected = true;
  if (e->event_id == HTTP_EVENT_ERROR) {
    int why = 0;
    esp_tls_get_and_clear_last_error((esp_tls_error_handle_t)e->data, &why, nullptr);
    // Most say so, some just hang up.
    open.refused = why == -MBEDTLS_ERR_SSL_FATAL_ALERT_MESSAGE || why == -MBEDTLS_ERR_SSL_CONN_EOF;
  }
  Job* job = open.job;
  if (e->event_id == HTTP_EVENT_HEADERS_SENT) release(job->result);  // a redirect may have had a text of its own
  if (e->event_id != HTTP_EVENT_ON_DATA) return ESP_OK;
  if (!job->failed && unwanted(job)) job->failed = "The plugin was stopped";
  if (!job->failed && millis() - started > MAX_TIME) job->failed = "Took longer than 30 s";
  if (!job->failed && job->result.length() + e->data_len > MAX_RESPONSE) job->failed = "Response is larger than 24 KB";
  // The client ignores what this returns and would read on, from a camera or a radio station for ever.
  if (job->failed) return esp_http_client_close(e->client);
  // Growing step by step may need the space twice, so take it at once if the server says how much.
  if (job->result.isEmpty()) job->result.reserve(constrain(esp_http_client_get_content_length(e->client), 0, (int)MAX_RESPONSE));
  // String grows in place where it can. std::string would double, and so need three times the memory for a moment.
  if (!job->result.concat((const char*)e->data, e->data_len)) {
    job->failed = "Out of memory";
    return esp_http_client_close(e->client);
  }
  return ESP_OK;
}

static void closeHttp() {
  if (open.h) esp_http_client_cleanup(open.h);
  open = {};
}

static bool openHttp(Job* job, const std::string& server, bool any = false) {
  closeHttp();
  if (!strncasecmp(server.c_str(), "https", 5) && (freeMemory() < TLS_MEMORY || heap_caps_get_largest_free_block(MALLOC_CAP_8BIT) < TLS_BLOCK)) {
    job->result = "Not enough memory for https";
    return false;
  }
  open.job = job, open.any = any, open.server = server, open.ca = job->ca, open.headers = job->headers;
  esp_http_client_config_t c = {};
  c.url = job->url.c_str();
  c.method = job->post ? HTTP_METHOD_POST : HTTP_METHOD_GET;
  c.timeout_ms = 8000;
  c.event_handler = onHttp;
  c.buffer_size = 1024;
  c.buffer_size_tx = 1536;
  if (open.ca.empty()) {
    c.crt_bundle_attach = secure;
  } else {
    c.cert_pem = open.ca.c_str();
    // Home servers are addressed by IP, which this mbedTLS cannot match. Only holders of this private CA get this far.
    c.skip_cert_common_name_check = true;
  }
  // A redirect would carry an Authorization header to wherever it points.
  c.disable_auto_redirect = !job->headers.empty();
  open.h = esp_http_client_init(&c);
  if (!open.h) {
    job->result = "Not a valid URL";
    return false;
  }
  for (auto& kv : job->headers) esp_http_client_set_header(open.h, kv.first.c_str(), kv.second.c_str());
  if (job->post) esp_http_client_set_post_field(open.h, job->body.data(), job->body.size());
  return true;
}

static void runHttp(Job* job) {
  started = millis();
  size_t host = job->url.find("://");
  std::string server = job->url.substr(0, host == std::string::npos ? host : job->url.find_first_of("/?#", host + 3));
  // A POST gets a connection of its own: if an old one turned out to be dead, sending it again could do things twice.
  bool reuse = open.h && !job->post && server == open.server && job->ca == open.ca && job->headers == open.headers &&
               esp_http_client_set_url(open.h, job->url.c_str()) == ESP_OK;
  if (!reuse && !openHttp(job, server)) return closeHttp();
  open.job = job;
  esp_err_t err = esp_http_client_perform(open.h);
  if (reuse && err != ESP_OK && !job->failed && job->result.isEmpty()) {
    if (!openHttp(job, server)) return closeHttp();
    err = esp_http_client_perform(open.h);
  }
  // Also after a redirect to a server without RSA, but then not for a POST: the first server already has it.
  if (err == ESP_ERR_HTTP_CONNECT && open.refused && !open.any && job->ca.empty() && !(job->post && open.connected)) {
    if (!openHttp(job, server, true)) return closeHttp();
    err = esp_http_client_perform(open.h);
  }
  int64_t len = esp_http_client_get_content_length(open.h);
  if (err == ESP_OK && !job->failed && (len < 0 || (size_t)len == job->result.length())) {
    job->status = esp_http_client_get_status_code(open.h);
    if (!job->post && freeMemory() > LINGER_MEMORY + 4 * job->result.length()) return;
  } else {
    job->status = 0;
    job->result = job->failed ? job->failed : err == ESP_OK ? "Response was cut short" : esp_err_to_name(err);
  }
  closeHttp();
}

// A handshake takes seconds and 50 KB, and the client offers no way to end it. So once its plugin has stopped, the
// network fails for it (-Wl,--wrap in platformio.ini). Others, like the connection to the hub, are not concerned.
static Job* volatile running;
static TaskHandle_t task;

static bool cut() {
  Job* job = xTaskGetCurrentTaskHandle() == task ? running : nullptr;
  if (!job || !unwanted(job)) return false;
  if (!job->failed) job->failed = "The plugin was stopped";
  return true;
}

extern "C" int __real_mbedtls_net_recv(void* ctx, unsigned char* buf, size_t n);
extern "C" int __real_mbedtls_net_send(void* ctx, const unsigned char* buf, size_t n);
extern "C" int __wrap_mbedtls_net_recv(void* ctx, unsigned char* buf, size_t n) {
  return cut() ? MBEDTLS_ERR_NET_RECV_FAILED : __real_mbedtls_net_recv(ctx, buf, n);
}
extern "C" int __wrap_mbedtls_net_send(void* ctx, const unsigned char* buf, size_t n) {
  return cut() ? MBEDTLS_ERR_NET_SEND_FAILED : __real_mbedtls_net_send(ctx, buf, n);
}

static void runPing(Job* job) {
  job->status = -1;
  addrinfo hint = {}, *res = nullptr;
  hint.ai_family = AF_INET;
  if (getaddrinfo(job->url.c_str(), nullptr, &hint, &res) != 0 || !res) return;
  esp_ping_config_t c = ESP_PING_DEFAULT_CONFIG();
  c.count = 1;
  c.timeout_ms = 2000;
  c.task_stack_size = 3072;
  inet_addr_to_ip4addr(ip_2_ip4(&c.target_addr), &((sockaddr_in*)res->ai_addr)->sin_addr);
  c.target_addr.type = IPADDR_TYPE_V4;
  freeaddrinfo(res);

  struct Ctx { Job* job; SemaphoreHandle_t end; } ctx = {job, xSemaphoreCreateBinary()};
  esp_ping_callbacks_t cb = {};
  cb.cb_args = &ctx;
  cb.on_ping_success = [](esp_ping_handle_t h, void* arg) {
    uint32_t ms;
    esp_ping_get_profile(h, ESP_PING_PROF_TIMEGAP, &ms, sizeof ms);
    ((Ctx*)arg)->job->status = ms;
  };
  cb.on_ping_end = [](esp_ping_handle_t, void* arg) { xSemaphoreGive(((Ctx*)arg)->end); };
  esp_ping_handle_t h;
  if (esp_ping_new_session(&c, &cb, &h) == ESP_OK) {
    esp_ping_start(h);
    xSemaphoreTake(ctx.end, portMAX_DELAY);
    esp_ping_delete_session(h);
  }
  vSemaphoreDelete(ctx.end);
}

Job::~Job() {
  if (port && status >= 0) close(status);
}

static void runConnect(Job* job) {
  job->status = -1;
  addrinfo hint = {}, *res = nullptr;
  hint.ai_family = AF_INET, hint.ai_socktype = SOCK_STREAM;
  if (getaddrinfo(job->url.c_str(), String(job->port).c_str(), &hint, &res) != 0 || !res) return;
  int s = socket(AF_INET, SOCK_STREAM, 0);
  if (s >= 0) {
    fcntl(s, F_SETFL, O_NONBLOCK);
    fd_set w;
    FD_ZERO(&w);
    FD_SET(s, &w);
    timeval limit = {8, 0};
    int err = 0;
    socklen_t n = sizeof err;
    bool ok = !connect(s, res->ai_addr, res->ai_addrlen) ||
              (errno == EINPROGRESS && select(s + 1, nullptr, &w, nullptr, &limit) == 1 && !getsockopt(s, SOL_SOCKET, SO_ERROR, &err, &n) && !err);
    if (ok) job->status = s;
    else close(s);
  }
  freeaddrinfo(res);
}

static void worker(void*) {
  task = xTaskGetCurrentTaskHandle();
  for (Job* job;;) {
    if (xQueueReceive(todo, &job, open.h ? pdMS_TO_TICKS(LINGER) : portMAX_DELAY) != pdTRUE) job = nullptr;
    busy = true;
    if (!job) {
      closeHttp();
      busy = false;
      continue;
    }
    running = job;
    if (unwanted(job)) job->status = -1;
    else job->ping ? runPing(job) : job->port ? runConnect(job) : runHttp(job);
    running = nullptr;
    if (unwanted(job)) release(job->result);  // nobody reads it, and the next plugin may need the room
    xQueueSend(finished, &job, portMAX_DELAY);
    busy = open.h;
  }
}

void begin() {
  todo = xQueueCreate(8, sizeof(Job*));
  finished = xQueueCreate(16, sizeof(Job*));
  // Not above mDNS, which has priority 1 on this core. A TLS handshake computes for seconds, and packets that
  // mDNS cannot fetch meanwhile stay in Wi-Fi buffers of 2.3 KB each until the memory is gone.
  xTaskCreatePinnedToCore(worker, "net", 7168, nullptr, 1, nullptr, 0);
}

void submit(Job* job) {
  if (xQueueSend(todo, &job, 0) == pdTRUE) return;
  job->status = job->ping || job->port ? -1 : 0;
  job->result = "Too many requests are waiting";
  if (xQueueSend(finished, &job, 0) != pdTRUE) delete job;
}

// lwIP remembers every connection for 2 minutes after its end. With a request every few seconds those records settle
// all over the heap, until TLS finds no piece large enough. 2 s are plenty for the last packet to be repeated.
static void forgetClosed(void*) {
  for (tcp_pcb *p = tcp_tw_pcbs, *next; p; p = next) {
    next = p->next;
    if (tcp_ticks - p->tmr > 4) tcp_abort(p);  // counted in 0.5 s; sends nothing for a closed connection
  }
}

void poll(const std::function<void(Job&)>& done) {
  static uint32_t last;
  if (millis() - last > 1000) {
    last = millis();
    tcpip_callback_with_block(forgetClosed, nullptr, 0);
  }
  Job* job;
  while (xQueueReceive(finished, &job, 0) == pdTRUE) {
    done(*job);
    delete job;
  }
}
}
