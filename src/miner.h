// Copyright (C) 2026 RayvenClaw. Additional permission: see LICENSE-EXCEPTION.
// SPDX-License-Identifier: GPL-3.0-only WITH AdditionRef-CYD-M-exception
#pragma once
#include <Arduino.h>

// Bitcoin hashing for the NerdMiner plugin, with the routine of github.com/bitmaker-hub/nerdminer_v2 (see miner.cpp).
namespace miner {
void start(const uint8_t header[80], double difficulty);  // replaces the running job
void stop();
struct Share { uint32_t nonce; double difficulty; };
bool take(Share& s);   // a hash that reaches the difficulty of the current job
uint32_t kiloHashes(); // since the first start()
double best();         // highest difficulty since the first start()
}
