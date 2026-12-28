// Copyright (C) 2026 RayvenClaw. Additional permission: see LICENSE-EXCEPTION.
// SPDX-License-Identifier: (GPL-3.0-only WITH AdditionRef-CYD-M-exception) AND MIT AND Apache-2.0
//
// The hashing below is taken from NerdMiner v2, https://github.com/bitmaker-hub/nerdminer_v2
// (src/mining.cpp and src/utils.cpp at 2175ca6), and adapted to run as a service for a plugin:
//
// MIT License
//
// Copyright (c) 2023 Bitmaker
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in all
// copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.
//
// Previous work:
// HAN Miner - Copyright (c) 2022 Valerio Vaccaro
//
// NerdMiner modelled its nerd_sha_ll functions on hal/sha_ll.h of ESP-IDF,
// Copyright 2020-2021 Espressif Systems (Shanghai) CO LTD, Apache License 2.0.
#include "miner.h"

#include <hal/sha_ll.h>
#include <mbedtls/sha256.h>
#include <sha/sha_parallel_engine.h>
#include <soc/dport_reg.h>
#include "app.h"

namespace miner {
// ---- from NerdMiner v2

static inline bool nerd_sha_ll_read_digest_swap_if(uint32_t* ptr) {
  DPORT_INTERRUPT_DISABLE();
  uint32_t fin = DPORT_SEQUENCE_REG_READ(SHA_TEXT_BASE + 7 * 4);
  if ((uint32_t)(fin & 0xFFFF) != 0) {
    DPORT_INTERRUPT_RESTORE();
    return false;
  }
  ptr[7] = __builtin_bswap32(fin);
  for (int i = 0; i < 7; i++) ptr[i] = __builtin_bswap32(DPORT_SEQUENCE_REG_READ(SHA_TEXT_BASE + i * 4));
  DPORT_INTERRUPT_RESTORE();
  return true;
}

static inline void nerd_sha_hal_wait_idle() {
  while (DPORT_REG_READ(SHA_256_BUSY_REG)) {}
}

static inline void nerd_sha_ll_fill_text_block_sha256(const uint32_t* data_words) {
  volatile uint32_t* reg_addr_buf = (volatile uint32_t*)(SHA_TEXT_BASE);
#pragma GCC unroll 16
  for (int i = 0; i < 16; i++) reg_addr_buf[i] = data_words[i];
}

static inline void nerd_sha_ll_fill_text_block_sha256_upper(const uint32_t* data_words, uint32_t nonce) {
  volatile uint32_t* reg_addr_buf = (volatile uint32_t*)(SHA_TEXT_BASE);
  reg_addr_buf[0] = data_words[0];
  reg_addr_buf[1] = data_words[1];
  reg_addr_buf[2] = data_words[2];
  reg_addr_buf[3] = __builtin_bswap32(nonce);
  reg_addr_buf[4] = 0x80000000;
#pragma GCC unroll 10
  for (int i = 5; i < 15; i++) reg_addr_buf[i] = 0;
  reg_addr_buf[15] = 0x00000280;
}

static inline void nerd_sha_ll_fill_text_block_sha256_double() {
  volatile uint32_t* reg_addr_buf = (volatile uint32_t*)(SHA_TEXT_BASE);
  reg_addr_buf[8] = 0x80000000;
#pragma GCC unroll 6
  for (int i = 9; i < 15; i++) reg_addr_buf[i] = 0;
  reg_addr_buf[15] = 0x00000100;
}

static const double truediffone = 26959535291011309493156476344723991336010898738574164086137773096960.0;

/* Converts a little endian 256 bit value to a double */
static double le256todouble(const uint32_t* target) {
  const uint64_t* data64 = (const uint64_t*)target;
  return data64[3] * 6277101735386680763835789423207666416102355444464034512896.0 +
         data64[2] * 340282366920938463463374607431768211456.0 + data64[1] * 18446744073709551616.0 + data64[0];
}

static double diff_from_target(const uint32_t* target) {
  double dcut64 = le256todouble(target);
  return truediffone / (dcut64 ? dcut64 : 1);
}

// minerWorkerHw() for the ESP32, for a part of the numbers. True if one of them reaches `least`.
static bool IRAM_ATTR search(const uint32_t* sha_buffer, uint32_t& n, uint32_t end, double least, uint32_t* hash, double& found) {
  for (; n != end; ++n) {
    nerd_sha_ll_fill_text_block_sha256(sha_buffer);
    sha_ll_start_block(SHA2_256);

    nerd_sha_hal_wait_idle();
    nerd_sha_ll_fill_text_block_sha256_upper(sha_buffer + 16, n);
    sha_ll_continue_block(SHA2_256);

    nerd_sha_hal_wait_idle();
    sha_ll_load(SHA2_256);

    nerd_sha_hal_wait_idle();
    nerd_sha_ll_fill_text_block_sha256_double();
    sha_ll_start_block(SHA2_256);

    nerd_sha_hal_wait_idle();
    sha_ll_load(SHA2_256);
    if (nerd_sha_ll_read_digest_swap_if(hash) && (found = diff_from_target(hash)) >= least) return true;
  }
  return false;
}

// ---- the service around it

static struct Job {
  uint32_t header[20];  // as bytes
  double difficulty;
  uint32_t number;  // 0 = nothing to do
} job;
static portMUX_TYPE lock = portMUX_INITIALIZER_UNLOCKED;
static QueueHandle_t shares;
static bool running;
static volatile uint32_t kilo;
static double record;

// Once more in software, because a wrong share counts against the user at the pool.
static bool correct(const uint32_t* header, uint32_t nonce, const uint32_t* hash) {
  uint32_t h[20], out[8];
  memcpy(h, header, sizeof h);
  h[19] = nonce;
  mbedtls_sha256_ret((const uint8_t*)h, sizeof h, (uint8_t*)out, 0);
  mbedtls_sha256_ret((const uint8_t*)out, sizeof out, (uint8_t*)out, 0);
  return !memcmp(out, hash, sizeof out);
}

static void work(void*) {
  constexpr uint32_t PART = 4096;  // about 15 ms
  constexpr esp_sha_type engines[] = {SHA1, SHA2_256, SHA2_512};
  Job mine = {};
  uint32_t n = 0, swapped[20], hashes = 0;
  for (;;) {
    portENTER_CRITICAL(&lock);
    bool other = mine.number != job.number;
    if (other) mine = job;
    if (!mine.number) running = false;
    portEXIT_CRITICAL(&lock);
    if (!mine.number) vTaskDelete(nullptr);  // staying would split the free memory in two
    if (other) {
      n = 0;
      for (int i = 0; i < 20; i++) swapped[i] = __builtin_bswap32(mine.header[i]);
    }
    // All engines share the memory their text is written to. While they are taken, TLS calculates in software;
    // while TLS has one, this waits.
    for (auto e : engines) esp_sha_lock_engine(e);
    uint32_t hash[8] __attribute__((aligned(8))), first = n, end = n + PART;
    double found = 0;
    // Anything better than the record counts too, but only a share is reported.
    bool hit = search(swapped, n, end, min(mine.difficulty, max(record, 1e-6)), hash, found);
    for (auto e : engines) esp_sha_unlock_engine(e);
    hashes += n - first;
    if (hashes >= 1000) kilo += hashes / 1000, hashes %= 1000;
    if (hit) {
      if (correct(mine.header, n, hash)) {
        portENTER_CRITICAL(&lock);
        if (found > record) record = found;
        portEXIT_CRITICAL(&lock);
        Share s = {n, found};
        if (found >= mine.difficulty) xQueueSend(shares, &s, 0);
      }
      n++;
    }
    vTaskDelay(1);  // the idle task frees the memory of finished ones
  }
}

void start(const uint8_t header[80], double difficulty) {
  static StaticQueue_t queue;
  static uint8_t slots[4 * sizeof(Share)];
  if (!shares) shares = xQueueCreateStatic(4, sizeof(Share), slots, &queue);
  xQueueReset(shares);
  static uint32_t number;
  portENTER_CRITICAL(&lock);
  memcpy(job.header, header, 80);
  job.difficulty = difficulty;
  job.number = ++number;
  bool create = !running;
  running = true;
  portEXIT_CRITICAL(&lock);
  if (!create || xTaskCreatePinnedToCore(work, "miner", 3072, nullptr, 1, nullptr, 0) == pdPASS) return;
  running = false;
  logLine("Not enough memory for the miner");
}

void stop() {
  portENTER_CRITICAL(&lock);
  job.number = 0;
  portEXIT_CRITICAL(&lock);
}

bool take(Share& s) { return shares && xQueueReceive(shares, &s, 0) == pdTRUE; }
uint32_t kiloHashes() { return kilo; }
double best() {
  portENTER_CRITICAL(&lock);
  double r = record;
  portEXIT_CRITICAL(&lock);
  return r;
}
}
