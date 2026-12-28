// Copyright (C) 2026 RayvenClaw. Additional permission: see LICENSE-EXCEPTION.
// SPDX-License-Identifier: GPL-3.0-only WITH AdditionRef-CYD-M-exception
// A smaller send buffer for TLS (-Wl,--wrap in platformio.ini). The library is built with 16 KB for each direction. What
// a server sends may need that, but nothing here sends more than a few hundred bytes at once.
#include <Arduino.h>
#include <esp_heap_caps.h>
#include <mbedtls/platform.h>
#include <mbedtls/platform_util.h>
#include <mbedtls/ssl.h>

constexpr size_t RECORD = 2048, BUFFER = RECORD + 512;  // header, padding and checksum take up to 333 bytes

extern "C" int __real_mbedtls_ssl_setup(mbedtls_ssl_context* s, const mbedtls_ssl_config* c);
extern "C" void __real_mbedtls_ssl_free(mbedtls_ssl_context* s);
extern "C" int __real_mbedtls_ssl_write(mbedtls_ssl_context* s, const unsigned char* data, size_t n);

extern "C" int __wrap_mbedtls_ssl_setup(mbedtls_ssl_context* s, const mbedtls_ssl_config* c) {
  if (int err = __real_mbedtls_ssl_setup(s, c)) return err;
  auto* small = (unsigned char*)heap_caps_realloc(s->out_buf, BUFFER, MALLOC_CAP_INTERNAL | MALLOC_CAP_8BIT);
  if (!small) return 0;
  ptrdiff_t moved = small - s->out_buf;
  for (auto p : {&s->out_buf, &s->out_ctr, &s->out_hdr, &s->out_len, &s->out_iv, &s->out_msg}) *p += moved;
  return 0;
}

// The library would first overwrite the 16 KB it believes to have.
extern "C" void __wrap_mbedtls_ssl_free(mbedtls_ssl_context* s) {
  if (s && s->out_buf) {
    mbedtls_platform_zeroize(s->out_buf, BUFFER);
    mbedtls_free(s->out_buf);
    s->out_buf = nullptr;
  }
  __real_mbedtls_ssl_free(s);
}

// Callers send the rest with the next call.
extern "C" int __wrap_mbedtls_ssl_write(mbedtls_ssl_context* s, const unsigned char* data, size_t n) {
  return __real_mbedtls_ssl_write(s, data, min(n, RECORD));
}
