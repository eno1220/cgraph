#include "sample.h"
#include <stddef.h>

#define LIMIT 10
#define ABS(n) ((n) < 0 ? -(n) : (n))

/// Current counter state.
typedef struct Counter {
    int value;
    int limit;
} Counter;

enum Status {
    READY,
    FULL,
};

static int clamp(int value);

/// Initialize an empty counter.
void reset(Counter *counter) {
    counter->value = 0;
    counter->limit = LIMIT;
}

static int clamp(int value) {
    int positive = ABS(value);
    return positive > LIMIT ? LIMIT : positive;
}

enum Status add(Counter *counter, int value) {
    counter->value = clamp(counter->value + value);
    return counter->value == counter->limit ? FULL : READY;
}
