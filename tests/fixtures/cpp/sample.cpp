#include <utility>

namespace stats {

struct Item {
    int value;
};

class Base {
public:
    virtual int value() const = 0;
};

/// Counter with a configurable initial value.
class Counter : public Base {
public:
    explicit Counter(int value) : current(value) {}
    int value() const override { return current; }
    int bump();
private:
    int current;
};

int Counter::bump() {
    return ++current;
}

using Count = int;

template <typename T>
T identity(T value) {
    return value;
}

Count total(Counter &counter) {
    return identity(counter.bump());
}

}
