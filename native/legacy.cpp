// Compatibility only. See vendor/HashLib4CPP/LICENSE.
#include "../vendor/HashLib4CPP/Crypto/HlpGrindahl256.h"
#include "../vendor/HashLib4CPP/Crypto/HlpGrindahl512.h"
#include "../vendor/HashLib4CPP/Crypto/HlpPanama.h"
#include "../vendor/HashLib4CPP/Crypto/HlpRadioGatun32.h"
#include "../vendor/HashLib4CPP/Crypto/HlpRadioGatun64.h"
#include <algorithm>
#include <cstring>
#include <iomanip>
#include <limits>
#include <memory>
#include <sstream>
#include <vector>

extern "C" IHash *legacy_new(int which) noexcept {
  try {
    IHash h;
    switch (which) {
    case 0:
      h = make_shared<Grindahl256>();
      break;
    case 1:
      h = make_shared<Grindahl512>();
      break;
    case 2:
      h = make_shared<Panama>();
      break;
    case 3:
      h = make_shared<RadioGatun32>();
      break;
    case 4:
      h = make_shared<RadioGatun64>();
      break;
    default:
      return nullptr;
    }
    h->Initialize();
    return new IHash(std::move(h));
  } catch (...) {
    return nullptr;
  }
}
extern "C" bool legacy_update(IHash *hash, const uint8_t *p,
                              int32_t n) noexcept {
  try {
    if (n > 0)
      (*hash)->TransformBytes(HashLibByteArray(p, p + n), 0, n);
    return true;
  } catch (...) {
    return false;
  }
}
extern "C" int legacy_end(IHash *hash, uint8_t *out) noexcept {
  try {
    auto bytes = (*hash)->TransformFinal()->GetBytes();
    if (bytes.size() != 32 && bytes.size() != 64)
      return 0;
    memcpy(out, bytes.data(), bytes.size());
    return int(bytes.size());
  } catch (...) {
    return 0;
  }
}
extern "C" void legacy_free(IHash *hash) noexcept {
  std::unique_ptr<IHash> owner(hash);
}
