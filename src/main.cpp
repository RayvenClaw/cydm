// Copyright (C) 2026 RayvenClaw. Additional permission: see LICENSE-EXCEPTION.
// SPDX-License-Identifier: GPL-3.0-only WITH AdditionRef-CYD-M-exception
#include <Preferences.h>
#include <WiFi.h>
#include <esp_ota_ops.h>
#include <esp_task_wdt.h>
#include <esp_timer.h>
#include <mbedtls/sha256.h>
#include "app.h"
#include "display.h"
#include "hub.h"
#include "net.h"
#include "plugins.h"
#include "shell.h"
#include "web.h"

SET_LOOP_TASK_STACK_SIZE(12 * 1024);  // Lua checks what is left of it before every nested call

DeviceConfig device;
static bool watched;
static SemaphoreHandle_t appMutex, logMutex;
// The last lines, one after the other. As strings of their own they would settle all over the heap and split it.
static char logText[4096];
static size_t logUsed;
static uint32_t logFirst, logCount;
static String password, id;
static uint32_t restartAt;
// The hub reads this out of an uploaded firmware file.
static const char VERSION_MARK[] = "CYDM-FIRMWARE-VERSION=" CYDM_VERSION ";";

AppLock::AppLock(uint32_t ms) { ok = xSemaphoreTakeRecursive(appMutex, ms == portMAX_DELAY ? ms : pdMS_TO_TICKS(ms)) == pdTRUE; }
AppLock::~AppLock() {
  if (ok) xSemaphoreGiveRecursive(appMutex);
}

const String& webPassword() { return password; }
const String& deviceId() { return id; }
void restartSoon() { restartAt = millis() + 700; }

String hex(const uint8_t* p, size_t n) {
  String s;
  char b[3];
  while (n--) snprintf(b, sizeof b, "%02x", *p++), s += b;
  return s;
}

const char* restartReason() {
  switch (esp_reset_reason()) {
    case ESP_RST_POWERON: return "power on";
    case ESP_RST_SW: return "requested";
    case ESP_RST_PANIC: return "crash";
    case ESP_RST_INT_WDT: case ESP_RST_TASK_WDT: case ESP_RST_WDT: return "stopped responding";
    case ESP_RST_BROWNOUT: return "power supply too weak";
    default: return "unknown";
  }
}

static size_t lowest = SIZE_MAX;
size_t freeMemory() {
  size_t n = heap_caps_get_free_size(MALLOC_CAP_8BIT);
  if (n < lowest) lowest = n;
  return n;
}
size_t lowestMemory() { return lowest; }

Unwatched::Unwatched() {
  if (watched) disableLoopWDT();
}
Unwatched::~Unwatched() {
  if (watched) enableLoopWDT();
}

String sha256Hex(const char* data, size_t n) {
  uint8_t out[32];
  mbedtls_sha256_ret((const uint8_t*)data, n, out, 0);
  return hex(out, sizeof out);
}

void logLine(const char* fmt, ...) {
  char buf[256];
  va_list a;
  va_start(a, fmt);
  vsnprintf(buf, sizeof buf, fmt, a);
  va_end(a);
  Serial.println(buf);
  xSemaphoreTake(logMutex, portMAX_DELAY);
  size_t n = strlen(buf) + 1;
  while (logUsed + n > sizeof logText) {
    size_t gone = strlen(logText) + 1;
    memmove(logText, logText + gone, logUsed -= gone);
    logFirst++;
  }
  memcpy(logText + logUsed, buf, n);
  logUsed += n, logCount++;
  xSemaphoreGive(logMutex);
}
void logSince(uint32_t n, const std::function<void(const char*)>& each) {
  xSemaphoreTake(logMutex, portMAX_DELAY);
  uint32_t i = logFirst;
  for (const char* l = logText; l < logText + logUsed; l += strlen(l) + 1)
    if (i++ >= n) each(l);
  xSemaphoreGive(logMutex);
}
uint32_t logNext() { return logCount; }

void loadDevice() {
  uint8_t mac[6];
  esp_read_mac(mac, ESP_MAC_WIFI_STA);
  id = hex(mac, 6);
  Preferences p;
  p.begin("cydm", false);
  device.name = p.isKey("name") ? p.getString("name") : "CYD " + id.substring(8);
  device.dim = p.getInt("dim", 0);
  device.brightness = p.getInt("bright", 200);
  device.flip = p.getBool("flip", false);
  device.invert = p.getBool("invert", false);
  device.tz = p.isKey("tz") ? p.getString("tz") : "CET-1CEST,M3.5.0,M10.5.0/3";
  if (p.isKey("autostart")) device.autostart = p.getString("autostart");
  if (p.isKey("webpw")) {
    password = p.getString("webpw");
  } else {
    // No characters that look alike on the display.
    static const char set[] = "abcdefghjkmnpqrstuvwxyz23456789";
    for (int i = 0; i < 10; i++) password += set[esp_random() % (sizeof set - 1)];
    p.putString("webpw", password);
  }
  p.end();
}

String setName(String name) {
  name.trim();
  if (!name.length() || name.length() > 40) return "The name needs 1 to 40 characters";
  device.name = name;
  return "";
}

void saveDevice() {
  Preferences p;
  p.begin("cydm", false);
  p.putInt("bright", device.brightness);
  p.putBool("flip", device.flip);
  p.putBool("invert", device.invert);
  p.putString("tz", device.tz);
  p.putString("name", device.name);
  p.putString("autostart", device.autostart);
  p.putInt("dim", device.dim);
  p.end();
}

void applyDevice() {
  display::setBrightness(device.brightness);
  display::setFlip(device.flip);
  display::setInvert(device.invert);
  configTzTime(device.tz.c_str(), "pool.ntp.org");
}

// Overrides a weak hook in the Arduino core: a new firmware stays on probation until loop() confirms it.
extern "C" bool verifyRollbackLater() { return true; }

// The bootloader only rolls back on a reset, so a new firmware that hangs has to be reset.
static esp_timer_handle_t probation;
static void startProbation() {
  esp_ota_img_states_t state;
  if (esp_ota_get_state_partition(esp_ota_get_running_partition(), &state) != ESP_OK || state != ESP_OTA_IMG_PENDING_VERIFY) return;
  esp_timer_create_args_t t = {};
  t.callback = [](void*) { esp_restart(); };
  t.name = "probation";
  if (esp_timer_create(&t, &probation) == ESP_OK) esp_timer_start_once(probation, 90 * 1000000ULL);
}

static bool confirmed;
bool onProbation() { return probation && !confirmed; }

static void serialCommand(String line) {
  line.trim();
  if (line.startsWith("wifi ")) {
    line = line.substring(5);
    int cut = line.lastIndexOf(' ');
    if (cut < 0) shell::connect(line, "");
    else shell::connect(line.substring(0, cut), line.substring(cut + 1));
  } else if (line == "info") {
    Serial.printf("CYD-M %s  http://%s  admin / %s\n", CYDM_VERSION, WiFi.localIP().toString().c_str(), password.c_str());
  } else if (line.startsWith("hub ")) {
    String err = hub::configure(line.substring(4));
    Serial.println(err.length() ? err : "ok");
  } else if (line == "detect") {
    display::forgetPanel();
    ESP.restart();
  } else if (line.length()) {
    Serial.println("Commands: info | detect | hub <url> | wifi <ssid> <password>");
  }
}

void setup() {
  Serial.begin(115200);
  startProbation();
  appMutex = xSemaphoreCreateRecursiveMutex();
  logMutex = xSemaphoreCreateMutex();
  AppLock lock;
  Serial.println(VERSION_MARK);
  logLine("CYD-M %s, last restart: %s", CYDM_VERSION, restartReason());
  loadDevice();
  display::begin();
  shell::begin();
  applyDevice();
  net::begin();
  plugins::begin();
  web::begin();
  hub::begin();
  // The default of 5 s is shorter than some TLS handshakes, which keep one core busy.
  esp_task_wdt_init(60, true);
  watched = true;
  enableLoopWDT();
}

void loop() {
  {
    AppLock lock;
    lv_timer_handler();
    plugins::loop();
    shell::loop();
    display::idle(device.dim);
  }
  freeMemory();  // for lowestMemory()
  hub::loop();  // without the lock: stopping the connection waits for a task that may want it
  if (restartAt && (int32_t)(millis() - restartAt) > 0) ESP.restart();
  static String line;
  while (Serial.available()) {
    char c = Serial.read();
    if (c == '\n' || c == '\r') {
      AppLock lock;
      serialCommand(line);
      line = "";
    } else if (line.length() < 120) {
      line += c;
    }
  }
  // Works even when the picture is unreadable: hold BOOT for 3 seconds to detect the panel again.
  static uint32_t released;
  if (digitalRead(0) == HIGH) released = millis();
  if (millis() - released > 3000) serialCommand("detect");
  // A version that cannot get online, or back to the hub it came from, could only be replaced over USB. It goes back too.
  if (!confirmed && millis() > 20000 && (!probation || (shell::reachable() && hub::reachable()))) {
    confirmed = true;
    hub::confirmed();
    esp_ota_mark_app_valid_cancel_rollback();
    if (probation) esp_timer_stop(probation);
  }
  delay(5);
}
