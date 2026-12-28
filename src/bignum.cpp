// Copyright (C) 2026 RayvenClaw. Additional permission: see LICENSE-EXCEPTION.
// SPDX-License-Identifier: GPL-3.0-only WITH AdditionRef-CYD-M-exception
// Multiplication for the elliptic curves of TLS, in place of the one in the ESP32 library (-Wl,--wrap in platformio.ini).
// That one locks, starts and stops the RSA hardware for every product, which for numbers this small takes far longer
// than the calculation.
#include <Arduino.h>
#include <mbedtls/bignum.h>

extern "C" int __real_mbedtls_mpi_mul_mpi(mbedtls_mpi* x, const mbedtls_mpi* a, const mbedtls_mpi* b);

extern "C" int __attribute__((optimize("O3"))) __wrap_mbedtls_mpi_mul_mpi(mbedtls_mpi* x, const mbedtls_mpi* a, const mbedtls_mpi* b) {
  constexpr size_t MAX = 17;  // words of 32 bits: P-521
  size_t n = a->n, m = b->n;
  while (n && !a->p[n - 1]) n--;
  while (m && !b->p[m - 1]) m--;
  if (n > MAX || m > MAX) return __real_mbedtls_mpi_mul_mpi(x, a, b);
  uint32_t out[2 * MAX];
  memset(out, 0, (n + m) * 4);
  for (size_t i = 0; i < n; i++) {
    uint32_t carry = 0, f = a->p[i];
    for (size_t k = 0; k < m; k++) {
      uint64_t v = (uint64_t)f * b->p[k] + out[i + k] + carry;  // at most (2^32-1)^2 + 2 (2^32-1) = 2^64-1
      out[i + k] = v;
      carry = v >> 32;
    }
    out[i + m] = carry;
  }
  int sign = a->s * b->s;  // x may be a or b
  if (int err = mbedtls_mpi_grow(x, n + m ? n + m : 1)) return err;
  memcpy(x->p, out, (n + m) * 4);
  memset(x->p + n + m, 0, (x->n - n - m) * 4);
  x->s = n && m ? sign : 1;
  return 0;
}

// Those calculations also ask for memory and give it back at almost every step, and the heap takes longer for that than
// they take to calculate. A small pool serves them instead. What a connection keeps is 48 bytes or less and stays out,
// or it would fill the pool. 24 blocks were enough for every server tried; without a free one, the heap is used.
extern "C" void* __real_esp_mbedtls_mem_calloc(size_t n, size_t size);
extern "C" void __real_esp_mbedtls_mem_free(void* p);
static union Block { Block* next; uint8_t data[104]; } pool[24], *spare;
static portMUX_TYPE lock = portMUX_INITIALIZER_UNLOCKED;

extern "C" void* __wrap_esp_mbedtls_mem_calloc(size_t n, size_t size) {
  static Block* unused = pool;
  uint64_t bytes = (uint64_t)n * size;
  if (bytes <= 48 || bytes > sizeof(Block)) return __real_esp_mbedtls_mem_calloc(n, size);
  portENTER_CRITICAL(&lock);
  Block* b = spare;
  if (b) spare = b->next;
  else if (unused < pool + 24) b = unused++;
  portEXIT_CRITICAL(&lock);
  return b ? memset(b, 0, sizeof *b) : __real_esp_mbedtls_mem_calloc(n, size);
}

extern "C" void __wrap_esp_mbedtls_mem_free(void* p) {
  Block* b = (Block*)p;
  if (b < pool || b >= pool + 24) return __real_esp_mbedtls_mem_free(p);
  portENTER_CRITICAL(&lock);
  b->next = spare;
  spare = b;
  portEXIT_CRITICAL(&lock);
}
