/* int not_me(void) { } */
#include <stdio.h>
#define LIMIT 10 // @@ macro LIMIT +0
#define SQUARE(x) \
    ((x) * (x)) // @@^1 macro SQUARE +1
#ifndef GUARD_H
#define GUARD_H // @@ macro GUARD_H +0
#endif
typedef unsigned int uint; // @@ type uint +0
typedef struct node { // @@ struct node +4 | type node_t +4
    int value;
    struct node *next;
    int (*compare)(const void *, const void *);
} node_t;
typedef struct { int x, y; } point; // @@ type point +0
typedef int (*handler)(int code, void *data); // @@ type handler +0
typedef enum { RED, GREEN = 3 } color; // @@ type color +0
enum state { ON, OFF }; // @@ enum state +0
union word { char c[4]; int i; }; // @@ union word +0
struct later;
extern int from_elsewhere;
static const char *names[] = { "int fake(void) {", "}" }; // @@ variable names +0
int counter = 0; // @@ variable counter +0
static int table[LIMIT][2]; // @@ variable table +0
struct node *head; // @@ variable head +0
int add(int a, int b); // @@ declaration add +0
static inline int add2(int a, int b) { return a + b; } // @@ function add2 +0
int // @@ function add +6
add(int a, int b)
{
    if (a > b) { return a; }
    for (int i = 0; i < b; i++) { a += '{'; }
    return a + b;
}
struct node *find(struct node *from, int value) { // @@ function find +5
    while (from && from->value != value) {
        from = from->next; /* } */
    }
    return from;
}
void (*choose(int n))(int) { return 0; } // @@ function choose +0
__attribute__((noinline)) void hot(void) { // @@ function hot +1
}
#if defined(_WIN32)
int open_it(const char *path) { // @@ function open_it +5
#else
int open_it(const char *path, int mode) {
#endif
    return path != 0;
}
#if 0
int never(void) { return 1; }
#endif
int old_style(a, b) int a; int b; { return a; } // @@ function old_style +0
unsigned long long big(void) { // @@ function big +2
    return 1ULL;
}
int main(int argc, char **argv) { // @@ function main +4
    uint n = SQUARE(3);
    printf("%d\n", add(n, counter));
    return 0;
}
