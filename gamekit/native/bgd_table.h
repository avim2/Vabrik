/* The tables that bgd_table.c fills with what the project uses of Godot's API. */
#ifndef BGD_TABLE_H
#define BGD_TABLE_H
#include <stdint.h>

typedef struct { const char *cls, *name; int64_t hash; } bgd_method_def;
typedef struct { uint32_t type; const char *name; int64_t hash; uint8_t is_static; } bgd_builtin_def;
typedef struct { const char *name; int64_t hash; } bgd_utility_def;

extern const bgd_method_def bgd_methods[];
extern const bgd_builtin_def bgd_builtins[];
extern const bgd_utility_def bgd_utilities[];
extern const char *const bgd_singletons[];
extern const uint32_t bgd_method_count, bgd_builtin_count, bgd_utility_count;
extern void *bgd_method_cache[], *bgd_builtin_cache[], *bgd_utility_cache[];
extern uint64_t bgd_singleton_cache[];

/* Hashes of the few methods that the runtime itself calls. */
extern const int64_t BGD_HASH_PACKED_SIZE, BGD_HASH_PACKED_RESIZE, BGD_HASH_NOTIFICATION, BGD_HASH_IS_CLASS, BGD_HASH_CALL_DEFERRED, BGD_HASH_RPC_CONFIG,
	BGD_HASH_CONNECT, BGD_HASH_DISCONNECT, BGD_HASH_IS_CONNECTED, BGD_HASH_CALLABLE_CALL_DEFERRED;
#endif
