package stats

import "fmt"

type Count int

// Counter stores the current value.
type Counter struct {
    value Count
    limit Count
}

type Value interface {
    Read() Count
}

func New(limit Count) *Counter {
    return &Counter{limit: limit}
}

func (c *Counter) Read() Count {
    return c.value
}

func (c *Counter) Add(n Count) {
    c.value += n
    if c.value > c.limit {
        c.value = c.limit
    }
}

func Show(c *Counter) {
    fmt.Println(c.Read())
}
