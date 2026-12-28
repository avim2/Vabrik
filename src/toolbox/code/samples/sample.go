package main

import (
	"fmt"
	str "strings"
)

const Limit = 10 // @@ const Limit +0
const (
	A = iota // @@ const A +0
	B        // @@ const B +0
	_
	C, D = 1, 2 // @@ const C +0 | const D +0
)

var table = map[string]int{ // @@ var table +2
	"func fake() {": 1,
}
var x, y int // @@ var x +0 | var y +0

type Name string // @@ type Name +0
type Alias = map[string][]int // @@ type Alias +0
type Server struct { // @@ struct Server +5
	Addr string `json:"addr{"`
	handler func(int) error
	inner struct{ a int }
	*Base
}
type Reader interface { // @@ interface Reader +4
	Read(p []byte) (n int, err error) // @@ method Read +0
	Close() error // @@ method Close +0
	fmt.Stringer
}
type (
	Pair[K comparable, V any] struct { // @@ struct Pair +3
		Key K
		Val V
	}
	Fn func(a, b int) int // @@ type Fn +0
)

func (s *Server) Start(addr string) error { // @@ method Server::Start +6
	go func() {
		fmt.Println(`func fake() { }`)
	}()
	r := '{'
	return nil
}
func (p Pair[K, V]) String() string { return "}" } // @@ method Pair::String +0
func Map[T, U any](in []T, f func(T) U) []U { // @@ func Map +2
	return nil
}
func multi( // @@ func multi +6
	a int,
	b string,
) (x int, err error) {
	type local struct{ a int }
	return
}
func empty() interface{} { return nil } // @@ func empty +0
func anon() struct{ a int } { return struct{ a int }{1} } // @@ func anon +0
func external(a int) int // @@ func external +0
func main() { // @@ func main +2
	fmt.Println(Limit, str.ToUpper("x"))
}
