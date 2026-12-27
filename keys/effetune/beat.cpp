// The beat tracker of EffeTune's Rhythm Analyzer (github.com/Frieve-A/effetune,
// 2.24.0, MIT, see LICENSE), on its own. Everything else in this folder is from
// there unchanged; weights/ is what its embed_models.py makes of the .bin files.
#include "rd6_engine.h"
#include <array>
#include <memory>

using namespace effetune::plugins::analyzer::rhythm_a3;

struct Beats {
  Rd6Engine engine;
  std::array<BeatEvent, 16> queue{};
  std::uint32_t head = 0, tail = 0;
  std::uint64_t samples = 0;
  double rate = 48000.0;
  static void forward(void *self, const BeatEvent &beat) {
    auto &b = *static_cast<Beats *>(self);
    b.queue[b.tail++ % 16u] = beat;
    if (b.tail - b.head > 16u)
      ++b.head;
  }
};

extern "C" {
// 48000, 96000 or 192000.
Beats *beats_new(double rate) {
  auto b = std::make_unique<Beats>();
  b->rate = rate;
  b->engine.sink.context = b.get();
  b->engine.sink.forward = &Beats::forward;
  b->engine.prepare(static_cast<std::uint32_t>(rate), rate);
  return b.release();
}
void beats_free(Beats *b) { delete b; }
// Beats a minute, from and to. It begins again if they are not what they were.
void beats_range(Beats *b, double low, double high) { b->engine.setRange(low, high); }
void beats_feed(Beats *b, const float *x, std::size_t n) {
  for (std::size_t i = 0; i < n; ++i)
    b->engine.sample(x[i], static_cast<double>(++b->samples) / b->rate);
}
// Seconds of sound so far when the next beat falls, and the spacing. 0 if there is none.
int beats_next(Beats *b, double *time, double *period, int *sure) {
  if (b->head == b->tail)
    return 0;
  const auto &beat = b->queue[b->head++ % 16u];
  *time = beat.time;
  *period = beat.period;
  *sure = beat.shown;
  return 1;
}
}
