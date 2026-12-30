/* Blood bindings for Godot 4: the C side of the runtime.
 *
 * Blood has no way to keep process-wide mutable state or to hand out C callbacks that carry a
 * pointer, so this file does both. It knows nothing about single Godot methods: the generated
 * bgd_table.c lists them, and the generated Blood code pushes arguments, calls, and takes the result:
 *
 *     push_i64(3); push_str("x"); mcall(METHOD, object_id, 2, KIND); in_i64()
 *
 * Three rules keep it safe:
 *   - Objects are named by instance id, never by pointer, so a freed object is an error message.
 *   - Everything that Blood cannot free itself (references, Arrays, Callables, ...) belongs to the
 *     frame of the engine callback that is running, and is released when that callback returns.
 *     What a class keeps in its fields is held by its instance (bgd_hold_*).
 *   - User code is only entered through Blood's @export functions, which contain traps.
 *
 * No libc header is included on purpose: only Clang's own headers are needed to compile this.
 */
#ifdef BGD_ENGINE_HEADER
#include "gdextension_interface.h"
#else
#include "bgd_godot.h"
#endif
#include "bgd_table.h"

typedef uint8_t u8;
typedef uint32_t u32;
typedef int32_t i32;
typedef uint64_t u64;
typedef int64_t i64;

#define TLS _Thread_local
#define COPY(d, s, n) __builtin_memcpy((d), (s), (n))
#define ZERO(d, n) __builtin_memset((d), 0, (n))

/* Kinds: the engine's Variant type numbers, then two of our own. */
enum { K_NIL = 0, K_BOOL = 1, K_INT = 2, K_FLOAT = 3, K_STRING = 4, K_NAME = 21, K_PATH = 22, K_RID = 23,
	K_OBJECT = 24, K_CALLABLE = 25, K_SIGNAL = 26, K_DICT = 27, K_ARRAY = 28, K_BYTES = 29, K_STRINGS = 34,
	K_VARIANT = 39, /* a whole Variant */
	K_REF = 40, /* a Ref<T> that the engine hands over with one reference */
	K_COUNT = 41 };

static const u8 SIZE[K_COUNT] = { 0, 1, 8, 8, 8, 8, 8, 16, 16, 12, 12, 24, 16, 16, 16, 16, 24, 36, 48, 64, 16, 8, 8, 8, 8,
	16, 16, 8, 8, 16, 16, 16, 16, 16, 16, 16, 16, 16, 16, 24, 8 };

#define NO_OBJECT (~(u64)0)
#define REFCOUNTED_BIT ((u64)1 << 63)

/* ---- The engine's functions ------------------------------------------------------------------ */

/* bgd defines BGD_AWAIT at the top of this file if the project has methods that wait. */
#ifdef BGD_AWAIT
#define AWAIT_FUNCTIONS(X) X(CallableCustomCreate2, callable_custom_create2)
#define OUTSIDE(f, a, b, c, d) outside((const void *)(f), (u64)(a), (u64)(b), (u64)(c), (u64)(d), 0, 0)
#define OUTSIDE3(f, a, b, c) OUTSIDE(f, a, b, c, 0)
#define OUTSIDE1(f, a) OUTSIDE(f, a, 0, 0, 0)
static u64 outside(const void *f, u64 a, u64 b, u64 c, u64 d, u64 e, u64 g);
#else
#define AWAIT_FUNCTIONS(X)
#define OUTSIDE(f, a, b, c, d) (f)(a, b, c, d)
#define OUTSIDE3(f, a, b, c) (f)(a, b, c)
#define OUTSIDE1(f, a) (f)(a)
#endif

#define ENGINE_FUNCTIONS(X) \
	AWAIT_FUNCTIONS(X) \
	X(MemAlloc2, mem_alloc2) \
	X(MemRealloc2, mem_realloc2) \
	X(MemFree2, mem_free2) \
	X(PrintErrorWithMessage, print_error_with_message) \
	X(PrintWarningWithMessage, print_warning_with_message) \
	X(VariantNewCopy, variant_new_copy) \
	X(VariantNewNil, variant_new_nil) \
	X(VariantDestroy, variant_destroy) \
	X(VariantGetType, variant_get_type) \
	X(VariantCanConvertStrict, variant_can_convert_strict) \
	X(VariantGetObjectInstanceId, variant_get_object_instance_id) \
	X(GetVariantFromTypeConstructor, get_variant_from_type_constructor) \
	X(GetVariantToTypeConstructor, get_variant_to_type_constructor) \
	X(GetVariantGetInternalPtrFunc, variant_get_ptr_internal_getter) \
	X(VariantGetPtrOperatorEvaluator, variant_get_ptr_operator_evaluator) \
	X(VariantGetPtrBuiltinMethod, variant_get_ptr_builtin_method) \
	X(VariantGetPtrConstructor, variant_get_ptr_constructor) \
	X(VariantGetPtrDestructor, variant_get_ptr_destructor) \
	X(VariantGetPtrUtilityFunction, variant_get_ptr_utility_function) \
	X(StringNewWithUtf8CharsAndLen2, string_new_with_utf8_chars_and_len2) \
	X(StringToUtf8Chars, string_to_utf8_chars) \
	X(StringNameNewWithUtf8CharsAndLen, string_name_new_with_utf8_chars_and_len) \
	X(PackedByteArrayOperatorIndex, packed_byte_array_operator_index) \
	X(PackedInt32ArrayOperatorIndex, packed_int32_array_operator_index) \
	X(PackedInt64ArrayOperatorIndex, packed_int64_array_operator_index) \
	X(PackedFloat32ArrayOperatorIndex, packed_float32_array_operator_index) \
	X(PackedFloat64ArrayOperatorIndex, packed_float64_array_operator_index) \
	X(PackedStringArrayOperatorIndex, packed_string_array_operator_index) \
	X(PackedStringArrayOperatorIndexConst, packed_string_array_operator_index_const) \
	X(PackedVector2ArrayOperatorIndex, packed_vector2_array_operator_index) \
	X(PackedVector3ArrayOperatorIndex, packed_vector3_array_operator_index) \
	X(PackedColorArrayOperatorIndex, packed_color_array_operator_index) \
	X(PackedVector4ArrayOperatorIndex, packed_vector4_array_operator_index) \
	X(PackedByteArrayOperatorIndexConst, packed_byte_array_operator_index_const) \
	X(PackedInt32ArrayOperatorIndexConst, packed_int32_array_operator_index_const) \
	X(PackedInt64ArrayOperatorIndexConst, packed_int64_array_operator_index_const) \
	X(PackedFloat32ArrayOperatorIndexConst, packed_float32_array_operator_index_const) \
	X(PackedFloat64ArrayOperatorIndexConst, packed_float64_array_operator_index_const) \
	X(PackedVector2ArrayOperatorIndexConst, packed_vector2_array_operator_index_const) \
	X(PackedVector3ArrayOperatorIndexConst, packed_vector3_array_operator_index_const) \
	X(PackedColorArrayOperatorIndexConst, packed_color_array_operator_index_const) \
	X(PackedVector4ArrayOperatorIndexConst, packed_vector4_array_operator_index_const) \
	X(DictionaryOperatorIndex, dictionary_operator_index) \
	X(ObjectMethodBindCall, object_method_bind_call) \
	X(ObjectMethodBindPtrcall, object_method_bind_ptrcall) \
	X(ObjectDestroy, object_destroy) \
	X(GlobalGetSingleton, global_get_singleton) \
	X(ObjectSetInstance, object_set_instance) \
	X(ObjectGetInstanceFromId, object_get_instance_from_id) \
	X(ObjectGetInstanceId, object_get_instance_id) \
	X(RefGetObject, ref_get_object) \
	X(RefSetObject, ref_set_object) \
	X(ClassdbConstructObject3, classdb_construct_object3) \
	X(ClassdbGetMethodBind, classdb_get_method_bind) \
	X(ClassdbRegisterExtensionClass6, classdb_register_extension_class6) \
	X(ClassdbRegisterExtensionClassMethod, classdb_register_extension_class_method) \
	X(ClassdbRegisterExtensionClassIntegerConstant, classdb_register_extension_class_integer_constant) \
	X(ClassdbRegisterExtensionClassProperty, classdb_register_extension_class_property) \
	X(ClassdbRegisterExtensionClassPropertyGroup, classdb_register_extension_class_property_group) \
	X(ClassdbRegisterExtensionClassPropertySubgroup, classdb_register_extension_class_property_subgroup) \
	X(ClassdbRegisterExtensionClassSignal, classdb_register_extension_class_signal) \
	X(ClassdbUnregisterExtensionClass, classdb_unregister_extension_class) \
	X(EditorAddPlugin, editor_add_plugin) \
	X(EditorRemovePlugin, editor_remove_plugin)

#define X(T, n) static GDExtensionInterface##T n;
ENGINE_FUNCTIONS(X)
#undef X

static GDExtensionClassLibraryPtr library;
static GDExtensionVariantFromTypeConstructorFunc from_type[K_VARIANT];
static GDExtensionTypeFromVariantConstructorFunc to_type[K_VARIANT];
static GDExtensionVariantGetInternalPtrFunc inner_of[K_VARIANT];
static GDExtensionPtrConstructor make_empty[K_VARIANT], make_copy[K_VARIANT];
static GDExtensionPtrDestructor destroy_of[K_VARIANT];
static GDExtensionPtrConstructor string_from_name, string_from_path, path_from_string;
static GDExtensionPtrBuiltInMethod packed_size[K_VARIANT], packed_resize[K_VARIANT];

/* The Blood side: @export functions of the generated glue. */
static struct {
	i32 (*setup)(u32 level);
	u64 (*create)(u32 cls, u64 object);
	i32 (*drop)(u32 cls, u64 state);
	i32 (*call)(u32 cls, u32 owner, u32 id, u64 state);
	i32 (*wait)(u32 cls, u32 owner, u32 id); /* runs a method that waits; 0 if there is none */
	i32 (*trap_code)(void);
	const char *(*trap_msg)(void);
} blood;

static u64 length_of(const char *s) {
	u64 n = 0;
	while (s[n]) n++;
	return n;
}

static void *allocate(u64 n) {
	void *p = mem_alloc2(n, 0);
	ZERO(p, n);
	return p;
}

/* ---- Values of any kind ---------------------------------------------------------------------- */

typedef union { u64 word[8]; u8 bytes[64]; double d; i64 i; void *p; } __attribute__((aligned(16))) value;

static int owns(u32 kind) {
	return kind == K_STRING || kind == K_NAME || kind == K_PATH || (kind >= K_CALLABLE && kind <= K_VARIANT);
}

static void val_init(u32 kind, void *p) {
	if (kind == K_VARIANT) variant_new_nil(p);
	else if (owns(kind)) make_empty[kind](p, 0);
	else ZERO(p, SIZE[kind]);
}

static void val_destroy(u32 kind, void *p) {
	if (kind == K_VARIANT) variant_destroy(p);
	else if (owns(kind)) destroy_of[kind](p);
}

static void val_copy(u32 kind, void *to, const void *from) {
	if (kind == K_VARIANT) variant_new_copy(to, from);
	else if (owns(kind)) { const void *a[1] = { from }; make_copy[kind](to, a); }
	else COPY(to, from, SIZE[kind]);
}

/* Whether a Variant is its type and, 8 bytes on, the value itself: true for the small types in every engine so far.
 * bgd_init looks; where it is not so, the engine's functions do the work. */
static u8 inside[K_COUNT];

static u32 type_of(const void *variant) { return inside[K_INT] ? *(const u32 *)variant : (u32)variant_get_type(variant); }

static void new_string(void *to, const char *p, u64 n) { string_new_with_utf8_chars_and_len2(to, n ? p : "", (i64)n); }
static void new_name(void *to, const char *p, u64 n) { string_name_new_with_utf8_chars_and_len(to, n ? p : "", (i64)n); }

/* ---- Per-thread state ------------------------------------------------------------------------ */

typedef struct { value v; const void *ptr; u32 kind; } cell;

struct inst;

typedef struct frame {
	struct frame *prev;
	struct inst *inst;
	struct part *part; /* the method runs on this part of the object only */
	const void *const *args;
	u32 count;
	u8 args_are_variants, ret_is_variant, ret_flag;
	void *ret;
	u32 top, refs, slots;
} frame;

typedef struct { u64 id; void *ref; } hold; /* ref == 0: id is a slot handle */

typedef struct { GDExtensionPropertyInfo p; u64 name, cls, hint_string; u32 meta; } info;

enum { MAX_CELLS = 4096 };

typedef struct {
	cell *cells; /* never moves: the engine keeps pointers into it during a call */
	u32 top;
	/* The last value that came in: a result, or an argument. */
	value in_v;
	const void *in_ptr;
	u32 in_kind, in_owned; /* in_owned: the kind to destroy in in_v, or 0 */
	u64 in_object;
	u8 in_has_object;
	u64 text; /* a String made from a StringName or NodePath */
	u8 text_live;
	frame *frame;
	void **refs;
	u32 nrefs, cap_refs;
	u64 *slots;
	u32 nslots, cap_slots;
	hold *late; /* released when the outermost callback returns */
	u32 nlate, cap_late;
	hold *holds;
	u32 nholds, cap_holds;
	info *infos;
	u32 ninfos, cap_infos;
	struct fiber *fiber; /* the method that waits which runs now, on a stack of its own */
} thread;

static TLS thread self_;
static thread *main_thread;
#ifdef BGD_AWAIT
static TLS thread *home; /* on the stack of a method that waits: the data of the thread itself */
#endif

static thread *me(void) {
#ifdef BGD_AWAIT
	if (home) return home;
#endif
	return &self_;
}

static thread *here(void) {
	thread *t = me();
	if (!t->cells) t->cells = mem_alloc2(sizeof(cell) * MAX_CELLS, 0);
	return t;
}

#define GROW(list, n, cap) \
	do { \
		if ((n) == (cap)) { \
			(cap) = (cap) ? (cap) * 2 : 32; \
			(list) = (list) ? mem_realloc2((list), sizeof(*(list)) * (cap), 0) : mem_alloc2(sizeof(*(list)) * (cap), 0); \
		} \
	} while (0)

/* ---- Errors ---------------------------------------------------------------------------------- */

typedef struct { char s[1024]; u32 n; } text;

static void add(text *t, const char *s) {
	while (s && *s && t->n < sizeof t->s - 1) t->s[t->n++] = *s++;
	t->s[t->n] = 0;
}

static void add_bytes(text *t, const char *s, u64 n) {
	for (u64 i = 0; i < n && t->n < sizeof t->s - 1; i++) t->s[t->n++] = s[i];
	t->s[t->n] = 0;
}

static void add_int(text *t, i64 v) {
	char b[24];
	int i = 23;
	u64 u = v < 0 ? 0 - (u64)v : (u64)v;
	b[23] = 0;
	do b[--i] = (char)('0' + u % 10); while (u /= 10);
	if (v < 0) b[--i] = '-';
	add(t, b + i);
}

static void fail_in(const char *what, const char *where) {
	print_error_with_message(what, what, where ? where : "blood", "blood", 0, 0);
}

static void fail2(const char *cls, const char *method, const char *what) {
	text where = { { 0 }, 0 };
	add(&where, cls);
	if (method) { add(&where, "."); add(&where, method); }
	text msg = { { 0 }, 0 };
	add(&msg, where.s);
	add(&msg, ": ");
	add(&msg, what);
	fail_in(msg.s, where.s);
}

/* ---- Slots: Arrays, Dictionaries, Callables and Signals that Blood names by a handle ----------- */

typedef struct { value v; u32 gen; i32 holds; u32 next; u8 live; } slot;
enum { CHUNK = 1024, MAX_CHUNKS = 4096 };
static slot *chunks[MAX_CHUNKS];
static u32 slot_count, slot_free = 0; /* slot_free: index + 1 */
static volatile char slot_lock;

static void lock(void) { while (__atomic_test_and_set(&slot_lock, __ATOMIC_ACQUIRE)) {} }
static void unlock(void) { __atomic_clear(&slot_lock, __ATOMIC_RELEASE); }

static slot *slot_of(u64 h) {
	u32 i = (u32)h - 1;
	if (!h || i >= __atomic_load_n(&slot_count, __ATOMIC_ACQUIRE)) return 0;
	slot *s = &chunks[i / CHUNK][i % CHUNK];
	return s->live && s->gen == (u32)(h >> 32) ? s : 0;
}

/* Takes over the Variant in `v`. */
static u64 slot_new(const value *v) {
	thread *t = here();
	slot *s = 0;
	u32 i;
	lock();
	if (slot_free) {
		i = slot_free - 1;
		s = &chunks[i / CHUNK][i % CHUNK];
		slot_free = s->next;
	} else {
		i = slot_count;
		if (i / CHUNK < MAX_CHUNKS) {
			if (!chunks[i / CHUNK]) chunks[i / CHUNK] = allocate(sizeof(slot) * CHUNK);
			s = &chunks[i / CHUNK][i % CHUNK];
			__atomic_store_n(&slot_count, i + 1, __ATOMIC_RELEASE);
		}
	}
	if (s) {
		s->v = *v;
		s->gen++;
		s->holds = 0;
		s->live = 1;
	}
	unlock();
	if (!s) {
		value gone = *v;
		variant_destroy(&gone);
		fail_in("too many Arrays, Dictionaries, Callables and Signals are held by Blood code", 0);
		return 0;
	}
	u64 h = ((u64)s->gen << 32) | (i + 1);
	GROW(t->slots, t->nslots, t->cap_slots);
	t->slots[t->nslots++] = h;
	return h;
}

/* Frees the slot if nothing holds it. */
static void slot_drop(u64 h) {
	value v;
	int gone = 0;
	lock();
	slot *s = slot_of(h);
	if (s && s->holds == 0) {
		v = s->v;
		s->live = 0;
		s->next = slot_free;
		slot_free = (u32)h;
		gone = 1;
	}
	unlock();
	if (gone) variant_destroy(&v); /* may run other code, so outside the lock */
}

static int slot_hold(u64 h, int by) {
	lock();
	slot *s = slot_of(h);
	if (s) s->holds += by;
	int zero = s && s->holds == 0;
	unlock();
	return zero;
}

/* ---- References and frames ------------------------------------------------------------------- */

static void *ref_take(void *object) {
	void *r = 0;
	ref_set_object(&r, object);
	return r;
}

static void ref_drop(void *r) {
	if (r) ref_set_object(&r, 0);
}

/* The running callback owns `r` from now on. */
static void frame_owns(thread *t, void *r) {
	GROW(t->refs, t->nrefs, t->cap_refs);
	t->refs[t->nrefs++] = r;
}

static void cell_drop(cell *c) {
	if (c->ptr == &c->v) val_destroy(c->kind, &c->v);
}

static void pop_to(thread *t, u32 top) {
	while (t->top > top) cell_drop(&t->cells[--t->top]);
}

static void in_clear(thread *t) {
	u32 k = t->in_owned;
	if (k) { t->in_owned = 0; value v = t->in_v; val_destroy(k, &v); }
	if (t->text_live) { t->text_live = 0; u64 s = t->text; destroy_of[K_STRING](&s); }
	t->in_ptr = 0;
	t->in_kind = K_NIL;
	t->in_has_object = 0;
	t->in_object = 0;
}

static void thread_clear(thread *t) {
	void *all[6] = { t->cells, t->refs, t->slots, t->late, t->holds, t->infos };
	for (u32 i = 0; i < 6; i++) if (all[i]) mem_free2(all[i], 0);
	ZERO(t, sizeof *t);
}

static void frame_push(thread *t, frame *f) {
	in_clear(t);
	f->prev = t->frame;
	f->top = t->top;
	f->refs = t->nrefs;
	f->slots = t->nslots;
	t->frame = f;
}

static void frame_pop(thread *t, frame *f) {
	in_clear(t);
	pop_to(t, f->top);
	/* Releasing can run other callbacks, so look at the lists again every time. */
	while (t->nrefs > f->refs) ref_drop(t->refs[--t->nrefs]);
	while (t->nslots > f->slots) slot_drop(t->slots[--t->nslots]);
	if (!f->prev)
		while (t->nlate) {
			hold h = t->late[--t->nlate];
			if (h.ref) ref_drop(h.ref);
			else slot_drop(h.id);
		}
	t->frame = f->prev;
	/* Nobody tells us when a thread ends, so only the main thread keeps its buffers. */
	if (!t->frame && t != main_thread && !t->ninfos) thread_clear(t);
}

typedef struct inst inst;
static void *object_of(u64 id);

/* ---- Pushing arguments ----------------------------------------------------------------------- */

static cell *push(u32 kind) {
	thread *t = here();
	if (t->top == MAX_CELLS) {
		cell_drop(&t->cells[--t->top]);
	}
	cell *c = &t->cells[t->top++];
	c->kind = kind;
	c->ptr = &c->v;
	return c;
}

void bgd_push_nil(void) { variant_new_nil(&push(K_VARIANT)->v); }
void bgd_push_bool(_Bool b) { push(K_BOOL)->v.bytes[0] = b; }
void bgd_push_i64(i64 i) { push(K_INT)->v.i = i; }
void bgd_push_f64(double d) { push(K_FLOAT)->v.d = d; }
void bgd_push_rid(u64 id) { push(K_RID)->v.word[0] = id; }
void bgd_push_str(const char *p, size_t n) { new_string(&push(K_STRING)->v, p, n); }

static void make_name(u32 kind, void *to, const char *p, u64 n) {
	if (kind == K_NAME) { new_name(to, p, n); return; }
	u64 s;
	new_string(&s, p, n);
	const void *a[1] = { &s };
	path_from_string(to, a);
	destroy_of[K_STRING](&s);
}

/* The names and paths that the main thread uses again and again: to make one, the engine takes a lock and searches.
 * An entry stays until the end, because a call further out may be using it. A name gets one when it comes twice in a
 * row for the same place, so that names that are used once do not fill the table. */
typedef struct { u64 name, next; u32 n; u8 kind; char s[43]; } known_name;
enum { KNOWN_NAMES = 512 };
static known_name known_names[KNOWN_NAMES];
static u8 names_over;

static u64 name_hash(u32 kind, const char *p, u64 n) {
	u64 h = n << 8 | kind, x = 0;
	for (; n >= 8; p += 8, n -= 8) { COPY(&x, p, 8); h = (h ^ x) * 0x9E3779B97F4A7C15u; h ^= h >> 32; }
	for (x = 0; n; n--) x = x << 8 | (u8)*p++;
	h = (h ^ x) * 0x9E3779B97F4A7C15u;
	return h ^ h >> 32;
}

static void push_known(u32 kind, const char *p, u64 n) {
	cell *c = push(kind);
	if (n && n <= sizeof known_names[0].s && here() == main_thread && !names_over) {
		u64 h = name_hash(kind, p, n);
		known_name *k = &known_names[h % KNOWN_NAMES];
		if (!k->n) {
			if (k->next != h) k->next = h;
			else {
				make_name(kind, &k->name, p, n);
				COPY(k->s, p, n);
				k->kind = (u8)kind;
				k->n = (u32)n;
			}
		}
		if (k->n == n && k->kind == kind && !__builtin_memcmp(k->s, p, n)) { c->ptr = &k->name; return; }
	}
	make_name(kind, &c->v, p, n);
}

static void names_clear(void) {
	names_over = 1;
	for (u32 i = 0; i < KNOWN_NAMES; i++)
		if (known_names[i].n) { known_names[i].n = 0; destroy_of[known_names[i].kind](&known_names[i].name); }
}

void bgd_push_name(const char *p, size_t n) { push_known(K_NAME, p, n); }
void bgd_push_path(const char *p, size_t n) { push_known(K_PATH, p, n); }

void bgd_push_obj(u64 id) {
	cell *c = push(K_OBJECT);
	c->v.p = id ? object_of(id) : 0;
	if (!c->v.p) {
		c->ptr = 0;
		if (id) fail_in("an argument is an object that has been freed; null is passed instead", 0);
	}
}

/* A result: an object that is gone is simply null. */
void bgd_push_result(u64 id) { bgd_push_obj(id && object_of(id) ? id : 0); }

void bgd_push_slot(u64 h, u32 kind) {
	cell *c = push(kind);
	slot *s = slot_of(h);
	if (s && type_of(&s->v) == kind) { c->ptr = inner_of[kind](&s->v); return; }
	if (h) fail_in("an Array, Dictionary, Callable or Signal was used after it was released; keep it in a field of your class to keep it alive", 0);
	val_init(kind, &c->v);
}

/* The receiver of a method that changes it. */
void bgd_push_target(u64 h, u32 kind) {
	if (!h) fail_in("an Array or Dictionary was changed before it was made; make it with Array.new() or Dictionary.new()", 0);
	bgd_push_slot(h, kind);
}

typedef struct { float f[2]; } f2;
typedef struct { float f[3]; } f3;
typedef struct { float f[4]; } f4;
typedef struct { float f[6]; } f6;
typedef struct { float f[9]; } f9;
typedef struct { float f[12]; } f12;
typedef struct { float f[16]; } f16_;
typedef struct { i32 n[2]; } n2;
typedef struct { i32 n[3]; } n3;
typedef struct { i32 n[4]; } n4;

#define PLAIN(name, T, kind) \
	void bgd_push_##name(const T *p) { COPY(&push(kind)->v, p, sizeof(T)); } \
	T bgd_in_##name(void) { \
		T r; \
		ZERO(&r, sizeof r); \
		thread *t = here(); \
		if (t->in_kind == (kind) && t->in_ptr) COPY(&r, t->in_ptr, sizeof r); \
		return r; \
	}

PLAIN(vector2, f2, 5)
PLAIN(vector2i, n2, 6)
PLAIN(rect2, f4, 7)
PLAIN(rect2i, n4, 8)
PLAIN(vector3, f3, 9)
PLAIN(vector3i, n3, 10)
PLAIN(transform2d, f6, 11)
PLAIN(vector4, f4, 12)
PLAIN(vector4i, n4, 13)
PLAIN(plane, f4, 14)
PLAIN(quaternion, f4, 15)
PLAIN(aabb, f6, 16)
PLAIN(basis, f9, 17)
PLAIN(transform3d, f12, 18)
PLAIN(projection, f16_, 19)
PLAIN(color, f4, 20)

static u64 packed_len(u32 kind, const void *p) {
	i64 n = 0;
	packed_size[kind]((void *)p, 0, &n, 0);
	return (u64)n;
}

static void packed_set_len(u32 kind, void *p, u64 n) {
	i64 len = (i64)n, ignored = 0;
	const void *a[1] = { &len };
	packed_resize[kind](p, a, &ignored, 1);
}

#define PACKED(name, T, kind, at) \
	void bgd_push_##name(const T *p, size_t n) { \
		cell *c = push(kind); \
		make_empty[kind](&c->v, 0); \
		if (n) { packed_set_len(kind, &c->v, n); COPY(at(&c->v, 0), p, n * sizeof(T)); } \
	} \
	void bgd_in_##name(T *p, size_t n) { \
		thread *t = here(); \
		if (n && t->in_kind == (kind) && t->in_ptr && packed_len(kind, t->in_ptr) >= n) \
			COPY(p, at##_const(t->in_ptr, 0), n * sizeof(T)); \
	}

PACKED(bytes, u8, 29, packed_byte_array_operator_index)
PACKED(i32s, i32, 30, packed_int32_array_operator_index)
PACKED(i64s, i64, 31, packed_int64_array_operator_index)
PACKED(f32s, float, 32, packed_float32_array_operator_index)
PACKED(f64s, double, 33, packed_float64_array_operator_index)
PACKED(vector2s, f2, 35, packed_vector2_array_operator_index)
PACKED(vector3s, f3, 36, packed_vector3_array_operator_index)
PACKED(colors, f4, 37, packed_color_array_operator_index)
PACKED(vector4s, f4, 38, packed_vector4_array_operator_index)

void bgd_push_strs(u64 n) {
	cell *c = push(K_STRINGS);
	make_empty[K_STRINGS](&c->v, 0);
	if (n) packed_set_len(K_STRINGS, &c->v, n);
}

/* Fills item `i` of the string array pushed last. */
void bgd_strs_set(u64 i, const char *p, size_t n) {
	thread *t = here();
	void *s = packed_string_array_operator_index(&t->cells[t->top - 1].v, (i64)i);
	destroy_of[K_STRING](s);
	new_string(s, p, n);
}

/* Turns the value pushed last into a Variant. */
void bgd_to_var(void) {
	thread *t = here();
	cell *c = &t->cells[t->top - 1];
	if (c->kind == K_VARIANT) return;
	value v;
	void *null = 0;
	from_type[c->kind](&v, c->ptr ? (void *)c->ptr : (void *)&null);
	cell_drop(c);
	c->v = v;
	c->kind = K_VARIANT;
	c->ptr = &c->v;
}

/* ---- Taking results -------------------------------------------------------------------------- */

/* `v` becomes the current incoming value; the thread owns it. */
static void in_set(thread *t, u32 kind, const value *v) {
	in_clear(t);
	if (SIZE[kind] <= 16) { t->in_v.word[0] = v->word[0]; t->in_v.word[1] = v->word[1]; }
	else t->in_v = *v;
	t->in_ptr = &t->in_v;
	t->in_kind = kind;
	t->in_owned = owns(kind) ? kind : 0;
	if (kind == K_REF) {
		void *object = v->p;
		t->in_kind = K_OBJECT;
		if (object) frame_owns(t, object);
	}
}

static void in_view(thread *t, u32 kind, const void *p) {
	in_clear(t);
	t->in_ptr = p;
	t->in_kind = kind;
}

_Bool bgd_in_bool(void) { thread *t = here(); return t->in_kind == K_BOOL && t->in_ptr && *(const u8 *)t->in_ptr; }
i64 bgd_in_i64(void) { thread *t = here(); return t->in_kind == K_INT && t->in_ptr ? *(const i64 *)t->in_ptr : 0; }
double bgd_in_f64(void) { thread *t = here(); return t->in_kind == K_FLOAT && t->in_ptr ? *(const double *)t->in_ptr : 0; }
u64 bgd_in_rid(void) { thread *t = here(); return t->in_kind == K_RID && t->in_ptr ? *(const u64 *)t->in_ptr : 0; }

u64 bgd_in_obj(void) {
	thread *t = here();
	u64 id = 0;
	void *object = 0;
	if (t->in_has_object) {
		id = t->in_object;
		if (id) object = object_get_instance_from_id(id);
	} else if (t->in_kind == K_OBJECT && t->in_ptr) {
		object = *(void *const *)t->in_ptr;
		if (object) id = object_get_instance_id(object);
	}
	if (object && (id & REFCOUNTED_BIT)) frame_owns(t, ref_take(object));
	return id;
}

/* The type of the Variant that came in. Its content is what the next in_* call reads. */
u32 bgd_in_type(void) {
	thread *t = here();
	if (t->in_kind != K_VARIANT || !t->in_ptr) return t->in_kind;
	u32 kind = type_of(t->in_ptr);
	if (kind == K_OBJECT) {
		t->in_has_object = 1;
		t->in_object = variant_get_object_instance_id(t->in_ptr);
	} else if (kind) {
		t->in_ptr = inner_of[kind]((void *)t->in_ptr);
	}
	t->in_kind = kind;
	return kind;
}

/* Reads the Variant that came in as `kind`. False if it is something else. */
_Bool bgd_in_cast(u32 kind) {
	thread *t = here();
	if (t->in_kind != K_VARIANT || !t->in_ptr) return t->in_kind == kind;
	if (kind == K_VARIANT) return 1;
	u32 have = type_of(t->in_ptr);
	if (have == K_OBJECT || kind == K_OBJECT) {
		if (have != K_OBJECT && have != K_NIL) return 0;
		if (kind != K_OBJECT) return 0;
		bgd_in_type();
		t->in_has_object = 1; /* a nil is a null object */
		t->in_kind = K_OBJECT;
		return 1;
	}
	if (have != kind && !variant_can_convert_strict(have, kind)) return 0;
	value v;
	to_type[kind](&v, (void *)t->in_ptr);
	in_set(t, kind, &v);
	return 1;
}

static const void *in_string(thread *t) {
	if (!t->in_ptr) return 0;
	if (t->in_kind == K_STRING) return t->in_ptr;
	if (t->in_kind != K_NAME && t->in_kind != K_PATH) return 0;
	const void *a[1] = { t->in_ptr };
	u64 s;
	(t->in_kind == K_NAME ? string_from_name : string_from_path)(&s, a);
	if (t->text_live) destroy_of[K_STRING](&t->text);
	t->text = s;
	t->text_live = 1;
	t->in_kind = K_STRING;
	t->in_ptr = &t->text;
	return t->in_ptr;
}

/* How many bytes a text has as UTF-8, or how many items a packed array has. */
u64 bgd_in_len(void) {
	thread *t = here();
	const void *s = in_string(t);
	if (s) return (u64)string_to_utf8_chars(s, 0, 0);
	if (t->in_ptr && t->in_kind >= K_BYTES && t->in_kind < K_VARIANT) return packed_len(t->in_kind, t->in_ptr);
	return 0;
}

void bgd_in_text(char *p, size_t n) {
	const void *s = in_string(here());
	if (s && n) string_to_utf8_chars(s, p, (i64)n);
}

u64 bgd_in_item_len(u64 i) {
	thread *t = here();
	return t->in_kind == K_STRINGS ? (u64)string_to_utf8_chars(packed_string_array_operator_index_const(t->in_ptr, (i64)i), 0, 0) : 0;
}

void bgd_in_item(u64 i, char *p, size_t n) {
	thread *t = here();
	if (n && t->in_kind == K_STRINGS) string_to_utf8_chars(packed_string_array_operator_index_const(t->in_ptr, (i64)i), p, (i64)n);
}

u64 bgd_in_slot(u32 kind) {
	thread *t = here();
	if (t->in_kind != kind || !t->in_ptr) return 0;
	value v;
	from_type[kind](&v, (void *)t->in_ptr);
	return slot_new(&v);
}

/* ---- Calling the engine ---------------------------------------------------------------------- */

static const char *const CALL_ERRORS[] = { "", "no such method", "wrong type for argument ", "too many arguments",
	"too few arguments", "the object is null", "the method is not const" };

static GDExtensionMethodBindPtr method_bind(const char *cls, const char *name, i64 hash) {
	u64 c, m;
	new_name(&c, cls, length_of(cls));
	new_name(&m, name, length_of(name));
	GDExtensionMethodBindPtr b = classdb_get_method_bind(&c, &m, hash);
	destroy_of[K_NAME](&c);
	destroy_of[K_NAME](&m);
	return b;
}

static GDExtensionMethodBindPtr method_at(u32 m) {
	GDExtensionMethodBindPtr b = bgd_method_cache[m];
	if (!b) {
		b = method_bind(bgd_methods[m].cls, bgd_methods[m].name, bgd_methods[m].hash);
		bgd_method_cache[m] = (void *)b;
		if (!b) fail2(bgd_methods[m].cls, bgd_methods[m].name, "this Godot version does not have this method in this form; run `bgd api` for your version");
	}
	return b;
}

/* Finds the object and the method. Returns 0 after an error message. */
static int ready(u32 m, u64 id, void **object, GDExtensionMethodBindPtr *b) {
	*object = 0;
	if (id != NO_OBJECT) {
		*object = id ? object_of(id) : 0;
		if (!*object) {
			fail2(bgd_methods[m].cls, bgd_methods[m].name, id ? "called on an object that has been freed" : "called on a null object");
			return 0;
		}
	}
	*b = method_at(m);
	return *b != 0;
}

/* More than MAX_CELLS arguments were pushed: some are gone, so there can be no call. */
static int too_many(thread *t, u32 n, u32 kind) {
	u32 from = t->frame ? t->frame->top : 0;
	if (n <= t->top - from && t->top < MAX_CELLS) return 0;
	fail_in("a call has too many arguments and was left out", 0);
	pop_to(t, from);
	value r;
	val_init(kind, &r);
	in_set(t, kind, &r);
	return 1;
}

static void collect(thread *t, u32 n, const void **a) {
	cell *c = t->cells + (t->top - n);
	for (u32 i = 0; i < n; i++) a[i] = c[i].ptr;
}

void bgd_mcall(u32 m, u64 id, u32 n, u32 kind) {
	thread *t = here();
	if (too_many(t, n, kind)) return;
	u32 base = t->top - n;
	void *object;
	GDExtensionMethodBindPtr b;
	value r; /* on the stack: the call may come back into Blood and use the thread's own */
	val_init(kind, &r);
	if (ready(m, id, &object, &b)) {
		const void *a[n + 1];
		collect(t, n, a);
		object_method_bind_ptrcall(b, object, a, kind ? (void *)&r : 0);
	}
	pop_to(t, base);
	in_set(t, kind, &r);
}

/* The short ways for the most common calls: a method that only returns a plain value, or only takes one. */
#define SHORT_CALLS(name, T, by_value) \
	T bgd_get_##name(u32 m, u64 id) { \
		void *object; \
		GDExtensionMethodBindPtr b; \
		const void *a[1] = { 0 }; \
		T r; \
		ZERO(&r, sizeof r); \
		if (ready(m, id, &object, &b)) object_method_bind_ptrcall(b, object, a, &r); \
		return r; \
	} \
	void bgd_set_##name(u32 m, u64 id, by_value) { \
		void *object; \
		GDExtensionMethodBindPtr b; \
		T own = PASSED; /* the call may come back and change the caller's */ \
		const void *a[1] = { &own }; \
		if (ready(m, id, &object, &b)) object_method_bind_ptrcall(b, object, a, 0); \
	}

#define PASSED v
SHORT_CALLS(bool, _Bool, _Bool v)
SHORT_CALLS(i64, i64, i64 v)
SHORT_CALLS(f64, double, double v)
SHORT_CALLS(rid, u64, u64 v)
#undef PASSED
#define PASSED *v
SHORT_CALLS(vector2, f2, const f2 *v)
SHORT_CALLS(vector2i, n2, const n2 *v)
SHORT_CALLS(rect2, f4, const f4 *v)
SHORT_CALLS(rect2i, n4, const n4 *v)
SHORT_CALLS(vector3, f3, const f3 *v)
SHORT_CALLS(vector3i, n3, const n3 *v)
SHORT_CALLS(transform2d, f6, const f6 *v)
SHORT_CALLS(vector4, f4, const f4 *v)
SHORT_CALLS(vector4i, n4, const n4 *v)
SHORT_CALLS(plane, f4, const f4 *v)
SHORT_CALLS(quaternion, f4, const f4 *v)
SHORT_CALLS(aabb, f6, const f6 *v)
SHORT_CALLS(basis, f9, const f9 *v)
SHORT_CALLS(transform3d, f12, const f12 *v)
SHORT_CALLS(projection, f16_, const f16_ *v)
SHORT_CALLS(color, f4, const f4 *v)
#undef PASSED

/* A call where every argument is a Variant. The result is one too. */
void bgd_vcall(u32 m, u64 id, u32 n) {
	thread *t = here();
	if (too_many(t, n, K_VARIANT)) return;
	u32 base = t->top - n;
	void *object;
	GDExtensionMethodBindPtr b;
	value r;
	variant_new_nil(&r);
	if (ready(m, id, &object, &b)) {
		const void *a[n + 1];
		GDExtensionCallError e = { 0, 0, 0 };
		collect(t, n, a);
		variant_destroy(&r);
		object_method_bind_call(b, object, a, n, &r, &e);
		if (e.error) {
			text x = { { 0 }, 0 };
			add(&x, (u32)e.error <= 6 ? CALL_ERRORS[e.error] : "the call failed");
			if (e.error == GDEXTENSION_CALL_ERROR_INVALID_ARGUMENT) add_int(&x, e.argument + 1);
			fail2(bgd_methods[m].cls, bgd_methods[m].name, x.s);
		}
	}
	pop_to(t, base);
	in_set(t, K_VARIANT, &r);
}

/* A method of a built-in type. The first pushed value is the receiver, unless it is static. */
void bgd_bcall(u32 m, u32 n, u32 kind) {
	thread *t = here();
	if (too_many(t, n, kind)) return;
	u32 base = t->top - n;
	const bgd_builtin_def *d = &bgd_builtins[m];
	GDExtensionPtrBuiltInMethod f = (GDExtensionPtrBuiltInMethod)bgd_builtin_cache[m];
	if (!f) {
		u64 name;
		new_name(&name, d->name, length_of(d->name));
		f = variant_get_ptr_builtin_method(d->type, &name, d->hash);
		destroy_of[K_NAME](&name);
		bgd_builtin_cache[m] = (void *)f;
	}
	value r;
	val_init(kind, &r);
	if (f) {
		const void *a[n + 1];
		collect(t, n, a);
		if (d->is_static) OUTSIDE(f, 0, a, kind ? (void *)&r : 0, (i32)n);
		else OUTSIDE(f, (void *)a[0], a + 1, kind ? (void *)&r : 0, (i32)n - 1);
	} else fail2("built-in type", d->name, "this Godot version does not have this method in this form");
	pop_to(t, base);
	in_set(t, kind, &r);
}

void bgd_ucall(u32 m, u32 n, u32 kind) {
	thread *t = here();
	if (too_many(t, n, kind)) return;
	u32 base = t->top - n;
	GDExtensionPtrUtilityFunction f = (GDExtensionPtrUtilityFunction)bgd_utility_cache[m];
	if (!f) {
		u64 name;
		new_name(&name, bgd_utilities[m].name, length_of(bgd_utilities[m].name));
		f = variant_get_ptr_utility_function(&name, bgd_utilities[m].hash);
		destroy_of[K_NAME](&name);
		bgd_utility_cache[m] = (void *)f;
	}
	value r;
	val_init(kind, &r);
	if (f) {
		const void *a[n + 1];
		collect(t, n, a);
		OUTSIDE3(f, kind ? (void *)&r : 0, a, (i32)n);
	} else fail2("GD", bgd_utilities[m].name, "this Godot version does not have this function in this form");
	pop_to(t, base);
	in_set(t, kind, &r);
}

void bgd_construct(u32 kind, u32 which, u32 n) {
	thread *t = here();
	u32 base = t->top - n;
	const void *a[n + 1];
	value r;
	collect(t, n, a);
	ZERO(&r, sizeof r);
	GDExtensionPtrConstructor f = variant_get_ptr_constructor(kind, (i32)which);
	if (f) f(&r, a);
	else val_init(kind, &r);
	pop_to(t, base);
	in_set(t, kind, &r);
}

/* `right` is K_NIL for an operator with one operand. */
void bgd_oper(u32 op, u32 left, u32 right, u32 kind) {
	thread *t = here();
	u32 n = right ? 2 : 1, base = t->top - n;
	const void *a[2] = { 0, 0 };
	value r;
	collect(t, n, a);
	val_init(kind, &r);
	GDExtensionPtrOperatorEvaluator f = variant_get_ptr_operator_evaluator(op, left, right);
	if (f) f(a[0], a[1], &r);
	pop_to(t, base);
	in_set(t, kind, &r);
}

/* ---- Objects --------------------------------------------------------------------------------- */

static GDExtensionMethodBindPtr object_notification, object_is_class, object_call_deferred, node_rpc_config;

static void notify(void *object, i64 what) {
	u8 reversed = 0;
	const void *a[2] = { &what, &reversed };
	object_method_bind_ptrcall(object_notification, object, a, 0);
}

u64 bgd_new(const char *p, size_t n) {
	thread *t = here();
	u64 name;
	new_name(&name, p, n);
	void *object = classdb_construct_object3(&name);
	destroy_of[K_NAME](&name);
	if (!object) {
		text x = { { 0 }, 0 };
		add(&x, "Godot cannot create an object of class ");
		add_bytes(&x, p, n);
		fail_in(x.s, 0);
		return 0;
	}
	notify(object, 0); /* NOTIFICATION_POSTINITIALIZE */
	u64 id = object_get_instance_id(object);
	if (id & REFCOUNTED_BIT) frame_owns(t, object); /* it comes with one reference, which is ours */
	return id;
}

u64 bgd_single(u32 s) {
	u64 id = bgd_singleton_cache[s];
	if (id && object_get_instance_from_id(id)) return id;
	u64 name;
	new_name(&name, bgd_singletons[s], length_of(bgd_singletons[s]));
	void *object = global_get_singleton(&name);
	destroy_of[K_NAME](&name);
	id = object ? object_get_instance_id(object) : 0;
	bgd_singleton_cache[s] = id;
	return id;
}

_Bool bgd_alive(u64 id) { return id && object_get_instance_from_id(id); }

_Bool bgd_is(u64 id, const char *p, size_t n) {
	void *object = id ? object_get_instance_from_id(id) : 0;
	if (!object) return 0;
	u64 s;
	u8 r = 0;
	new_name(&s, p, n);
	const void *a[1] = { &s };
	object_method_bind_ptrcall(object_is_class, object, a, &r);
	destroy_of[K_NAME](&s);
	return r;
}

void bgd_free(u64 id) {
	if (id & REFCOUNTED_BIT) { fail_in("free: a RefCounted object is freed by itself when nothing uses it any more", 0); return; }
	void *object = id ? object_get_instance_from_id(id) : 0;
	if (object) object_destroy(object);
	else fail_in(id ? "free: the object has already been freed" : "free: the object is null", 0);
}

void bgd_error(u32 level, const char *p, size_t n, const char *where, size_t wn) {
	text x = { { 0 }, 0 }, w = { { 0 }, 0 };
	add_bytes(&x, p, n);
	add_bytes(&w, where, wn);
	(level ? print_error_with_message : print_warning_with_message)(x.s, x.s, w.s, "blood", 0, 0);
}

/* ---- Classes written in Blood ---------------------------------------------------------------- */

/* The virtual methods that the engine reaches in ways of their own. */
enum { H_INIT, H_NOTIFICATION, H_SET, H_GET, H_PROPERTY_LIST, H_CAN_REVERT, H_GET_REVERT, H_TO_STRING, HOOKS };
static const char *const HOOK_NAMES[HOOKS] = { "_init", "_notification", "_set", "_get", "_get_property_list", "_property_can_revert",
	"_property_get_revert", "_to_string" };

typedef struct uclass {
	struct uclass *next, *parent;
	char name[128];
	u64 sn, parent_sn, native_sn; /* StringNames */
	u32 index, flags;
	struct umethod *methods; /* newest first */
	struct umethod *hooks[HOOKS];
	u64 spares[16]; /* boxes for fields that are lent, empty now; under `lock` */
	u32 nspares;
} uclass;

typedef struct umethod {
	struct umethod *next;
	uclass *owner;
	char name[128];
	u64 sn;
	u32 id, count, required;
	u8 is_virtual, is_static, has_ret, ret_kind, waits;
	u8 kinds[32];
	u64 classes[32]; /* StringNames of what object arguments have to be, or 0 */
	value defaults[32]; /* Variants; the last ones belong to the last arguments */
} umethod;

enum { CLASS_TOOL = 1, CLASS_ABSTRACT = 2, CLASS_PLUGIN = 4, CLASS_EDITOR = 8 };
enum { METHOD_RET = 1, METHOD_STATIC = 2, METHOD_VIRTUAL = 4, METHOD_CONST = 8, METHOD_WAITS = 16 };

/* While a method emits a signal, others may use the object: its fields get a state of their own. In a method of a
 * parent class these are only that class's fields, for calls to methods of that class: the rest is in use further out. */
typedef struct part {
	struct part *prev;
	uclass *cls;
	u64 state;
	hold *holds;
	u32 nholds;
} part;

struct inst {
	uclass *cls;
	part *part;
	void *object;
	u64 id, state;
	volatile u8 busy;
	void *volatile owner; /* the thread that made it busy */
	u8 dead, gone;
	u32 pins;
	hold *holds;
	u32 nholds, cap_holds;
	/* Callbacks without a result that came while the object was busy. */
	struct { umethod *m; i64 what; } pending[32];
	u32 npending;
	struct fiber *fibers; /* its methods that wait */
	u32 ready; /* how many of them could go on, but the object was busy */
};

/* The object with this id, or 0. The running method's own object needs no search. */
static void *object_of(u64 id) {
	frame *f = here()->frame;
	if (f && f->inst && f->inst->id == id && !f->inst->gone) return f->inst->object;
	return object_get_instance_from_id(id);
}

static uclass *classes;

static uclass *class_at(u32 index) {
	for (uclass *c = classes; c; c = c->next)
		if (c->index == index) return c;
	return 0;
}

static umethod *hook_of(uclass *c, u32 which) {
	for (; c; c = c->parent)
		if (c->hooks[which]) return c->hooks[which];
	return 0;
}

static int same_text(const char *a, const char *b) {
	while (*a && *a == *b) { a++; b++; }
	return *a == *b;
}

/* in_use: a method further out has read the fields, and may still use what they referred to. */
static void release_holds(hold *h, u32 n, int in_use) {
	thread *t = here();
	for (u32 i = 0; i < n; i++) {
		if (h[i].ref ? !in_use : !slot_hold(h[i].id, -1)) {
			if (h[i].ref) ref_drop(h[i].ref);
			continue;
		}
		if (t->frame) { GROW(t->late, t->nlate, t->cap_late); t->late[t->nlate++] = h[i]; }
		else if (h[i].ref) ref_drop(h[i].ref);
		else slot_drop(h[i].id);
	}
}

#ifdef _WIN32
__declspec(dllimport) void __stdcall Sleep(u32 ms);
__declspec(dllimport) u64 __stdcall GetTickCount64(void);
static void nap(void) { Sleep(1); }
static u64 now_ms(void) { return GetTickCount64(); }
#else
extern int usleep(unsigned us);
static TLS u64 naps;
static void nap(void) { naps++; usleep(1000); }
static u64 now_ms(void) { return naps; }
#endif

/* Makes the object busy for this thread, after waiting for other threads. Returns 0 if a method further
 * out on this thread has it, and -1 if another thread keeps it for longer than `limit` ms (0: no limit). */
static int take(inst *in, u32 limit) {
	u64 start = 0;
	for (u32 turn = 0;; turn++) {
		if (!__atomic_exchange_n(&in->busy, 1, __ATOMIC_ACQUIRE)) {
			__atomic_store_n(&in->owner, (void *)me(), __ATOMIC_RELAXED);
			return 1;
		}
		if (__atomic_load_n(&in->owner, __ATOMIC_RELAXED) == (void *)me()) return 0;
		if (turn < 2000) continue;
		if (!start) start = now_ms();
		else if (limit && now_ms() - start > limit) return -1;
		nap();
	}
}

static void release(inst *in) {
	__atomic_store_n(&in->owner, (void *)0, __ATOMIC_RELAXED);
	__atomic_store_n(&in->busy, 0, __ATOMIC_RELEASE);
}

/* Whether `c` is `base` or extends it. */
static int extends(uclass *c, uclass *base) {
	while (c && c != base) c = c->parent;
	return c != 0;
}

/* The running callback keeps what the part held until the whole object says what it holds. */
static void part_drop(inst *in) {
	thread *t = here();
	part *p = in->part;
	in->part = p->prev;
	for (u32 i = 0; i < p->nholds; i++) {
		if (p->holds[i].ref) frame_owns(t, p->holds[i].ref);
		else if (p->holds[i].id) {
			slot_hold(p->holds[i].id, -1);
			GROW(t->slots, t->nslots, t->cap_slots);
			t->slots[t->nslots++] = p->holds[i].id;
		}
	}
	if (p->holds) mem_free2(p->holds, 0);
	mem_free2(p, 0);
}

static void fibers_end(inst *in);

static void inst_finish(inst *in) {
	thread *t = here();
	if (in->fibers) fibers_end(in);
	frame f;
	ZERO(&f, sizeof f);
	frame_push(t, &f);
	hold *h = in->holds;
	u32 n = in->nholds;
	in->holds = 0;
	in->nholds = 0;
	if (in->state && !in->dead) blood.drop(in->cls->index, in->state);
	release_holds(h, n, 0);
	if (h) mem_free2(h, 0);
	mem_free2(in, 0);
	frame_pop(t, &f);
}

static const char *trap_text(void) {
	i32 code = blood.trap_code ? blood.trap_code() : 0;
	return code && blood.trap_msg ? blood.trap_msg() : 0;
}

static void report_trap(inst *in, uclass *c, const char *method, i32 rc, const char *msg) {
	if (in && in->dead) return; /* a call further in has said why */
	text x = { { 0 }, 0 };
	add(&x, msg && *msg ? msg : rc ? "the object's state is not available" : "Blood code trapped");
	if (in) {
		in->dead = 1;
		add(&x, ". The Blood fields of this object are lost, so it gets no more calls.");
	}
	fail2(c->name, method, x.s);
}

/* Runs one method of the object. The caller has filled in the arguments and the result. Returns 0 if the object is gone. */
static int enter(inst *in, umethod *m, frame *f);
static int fiber_next(inst *in);
static char fiber_trap[400]; /* what stopped the last method that waits */
static i32 fiber_start(thread *t, inst *in, umethod *m);

/* What came while the object was busy. Returns 0 if the object is gone. */
static int run_pending(inst *in) {
	while (!in->busy && !in->dead && !in->gone && (!in->part || in->part->cls == in->cls)) {
		umethod *m = 0;
		i64 what = 0;
		lock();
		if (in->npending) {
			m = in->pending[0].m;
			what = in->pending[0].what;
			in->npending--;
			for (u32 i = 0; i < in->npending; i++) in->pending[i] = in->pending[i + 1];
		}
		unlock();
		if (!m && !in->ready) return 1;
		if (!m) {
			if (!fiber_next(in)) return 0;
			continue;
		}
		const void *a[1] = { &what };
		frame f;
		ZERO(&f, sizeof f);
		f.args = a;
		f.count = m->count;
		if (!enter(in, m, &f)) return 0;
	}
	return 1;
}

/* Makes the call later, on the main thread. For methods without a result that Godot knows by name. */
static void call_later(inst *in, umethod *m, frame *f) {
	u32 n = m->count;
	value v[n + 1], ret;
	const void *a[n + 1];
	GDExtensionCallError e = { 0, 0, 0 };
	from_type[K_NAME](&v[0], &m->sn);
	a[0] = &v[0];
	for (u32 i = 0; i < n; i++) {
		void *null = 0;
		if (f->args_are_variants || m->kinds[i] == K_VARIANT) variant_new_copy(&v[i + 1], f->args[i]);
		else from_type[m->kinds[i]](&v[i + 1], f->args[i] ? (void *)f->args[i] : (void *)&null);
		a[i + 1] = &v[i + 1];
	}
	object_method_bind_call(object_call_deferred, in->object, a, n + 1, &ret, &e);
	if (!e.error) variant_destroy(&ret);
	for (u32 i = 0; i <= n; i++) variant_destroy(&v[i]);
}

/* The object is in the middle of another of its methods, whose code owns its fields. */
static void enter_busy(inst *in, umethod *m, frame *f) {
	if (!m->has_ret && (m->count == 0 || (m->count == 1 && m->is_virtual && m->kinds[0] == K_INT)) && in->npending < 32) {
		lock();
		in->pending[in->npending].m = m;
		in->pending[in->npending++].what = m->count ? *(const i64 *)f->args[0] : 0;
		unlock();
		return;
	}
	if (!m->has_ret && !m->is_virtual) { call_later(in, m, f); return; }
	fail2(m->owner->name, m->name, "called while another method of the same object is still running, and it has to return a value right now. "
								   "Emit signals with the generated emit_* functions, or make the outer call inside `this.unlocked { => ... }`");
}

/* The engine leaves plain results unset, and a method that fails sets none. */
static void ret_clear(umethod *m, void *ret) {
	if (ret && m->ret_kind && !owns(m->ret_kind) && m->ret_kind != K_OBJECT) ZERO(ret, SIZE[m->ret_kind]);
}

/* After a method: reports a trap, lets go of the object, and runs what came meanwhile. Returns 0 if the object is gone. */
static int leave(inst *in, umethod *m, frame *f, u32 pins, i32 rc, const char *msg) {
	if (rc != 1) {
		report_trap(in, m->owner, m->name, rc, msg);
		in->pins = pins;
		while (in->part != f->part) {
			blood.drop(in->part->cls->index, in->part->state); /* does nothing if the trap was in there */
			part_drop(in);
		}
		if (m->waits && !f->part) { /* its box is not in use, but empty */
			blood.drop(in->cls->index, in->state);
			in->state = 0;
		}
	}
	frame_pop(here(), f);
	/* Once it is released, another thread may free it, so look at everything before. */
	if (in->gone && !in->pins) { inst_finish(in); return 0; }
	u32 waiting = in->gone ? 0 : in->npending + in->ready;
	release(in);
	return waiting ? run_pending(in) : 1;
}

static int enter(inst *in, umethod *m, frame *f) {
	if (in->dead) return 1;
	if (m->waits && me() != main_thread) {
		if (m->is_virtual) fail2(m->owner->name, m->name, "a method that waits can only run on the main thread");
		else call_later(in, m, f);
		return 1;
	}
	int mine = take(in, 10000);
	if (mine < 0) {
		fail2(m->owner->name, m->name, "gave up after waiting 10 seconds for a method of this object that runs on another thread. "
									   "If this thread's method waits for that one, do the waiting inside `this.unlocked { => ... }`");
		return 1;
	}
	if (!mine) { enter_busy(in, m, f); return 1; }
	part *p = in->part;
	if (p && (m->waits ? p->cls != in->cls : !extends(p->cls, m->owner))) {
		enter_busy(in, m, f);
		release(in);
		return 1;
	}
	thread *t = here();
	u32 pins = in->pins;
	f->inst = in;
	f->part = p;
	frame_push(t, f);
	if (m->waits) return leave(in, m, f, pins, fiber_start(t, in, m), fiber_trap);
	i32 rc = blood.call(p ? p->cls->index : in->cls->index, m->owner->index, m->id, p ? p->state : in->state);
	return leave(in, m, f, pins, rc, rc == 1 ? 0 : trap_text());
}

static void enter_static(umethod *m, frame *f) {
	thread *t = here();
	frame_push(t, f);
	i32 rc = blood.call(m->owner->index, m->owner->index, m->id, 0);
	if (rc != 1) report_trap(0, m->owner, m->name, rc, trap_text());
	frame_pop(t, f);
}

/* What the generated code asks about the running callback. */

void bgd_arg(u32 i, u32 kind) {
	thread *t = here();
	frame *f = t->frame;
	in_clear(t);
	if (!f || i >= f->count) return;
	const void *p = f->args[i];
	if (f->args_are_variants) {
		in_view(t, K_VARIANT, p);
		if (kind != K_VARIANT && !bgd_in_cast(kind)) in_clear(t);
	} else in_view(t, kind, p);
}

/* Hands the value pushed last to the engine as the result. */
void bgd_ret(u32 kind) {
	thread *t = here();
	frame *f = t->frame;
	cell *c = &t->cells[t->top - 1];
	if (f && f->ret) {
		f->ret_flag = 1;
		if (f->ret_is_variant) {
			bgd_to_var();
			variant_destroy(f->ret);
			COPY(f->ret, &c->v, SIZE[K_VARIANT]);
			t->top--;
			return;
		}
		if (kind == K_VARIANT) bgd_to_var();
		if (kind == K_REF) {
			if (c->ptr) ref_set_object(f->ret, *(void *const *)c->ptr);
		} else if (kind == K_OBJECT) {
			*(void **)f->ret = c->ptr ? *(void *const *)c->ptr : 0;
		} else {
			value v;
			val_copy(kind, &v, c->ptr);
			val_destroy(kind, f->ret);
			COPY(f->ret, &v, SIZE[kind]);
		}
	}
	pop_to(t, t->top - 1);
}

/* Where argument `i` lies, for the plain types, or 0. */
static const void *arg_at(u32 i, u32 kind) {
	thread *t = here();
	frame *f = t->frame;
	if (!f || i >= f->count) return 0;
	const void *p = f->args[i];
	if (!f->args_are_variants) return p;
	if (inside[kind] && *(const u32 *)p == kind) return (const u8 *)p + 8;
	bgd_arg(i, kind);
	return t->in_kind == kind ? t->in_ptr : 0;
}

/* Hands a plain value to the engine as the result. */
static inline __attribute__((always_inline)) void ret_plain(u32 kind, const void *v, u64 size) {
	frame *f = here()->frame;
	if (!f || !f->ret) return;
	if (!f->ret_is_variant) COPY(f->ret, v, size);
	else if (inside[kind] && *(const u32 *)f->ret == K_NIL) {
		*(u32 *)f->ret = kind;
		COPY((u8 *)f->ret + 8, v, size);
	} else {
		COPY(&push(kind)->v, v, size);
		bgd_ret(kind);
	}
	f->ret_flag = 1;
}

#define SHORT_ARGS(name, T, kind) \
	T bgd_arg_##name(u32 i) { \
		T r; \
		ZERO(&r, sizeof r); \
		const void *p = arg_at(i, kind); \
		if (p) COPY(&r, p, sizeof r); \
		return r; \
	}
#define SHORT_ARGS_STRUCT(name, T, kind) SHORT_ARGS(name, T, kind) void bgd_ret_##name(const T *v) { ret_plain(kind, v, sizeof *v); }
#define SHORT_ARGS_NUMBER(name, T, kind) SHORT_ARGS(name, T, kind) void bgd_ret_##name(T v) { ret_plain(kind, &v, sizeof v); }

SHORT_ARGS_NUMBER(i64, i64, K_INT)
SHORT_ARGS_NUMBER(f64, double, K_FLOAT)
SHORT_ARGS_NUMBER(rid, u64, K_RID)
SHORT_ARGS_STRUCT(vector2, f2, 5)
SHORT_ARGS_STRUCT(vector2i, n2, 6)
SHORT_ARGS_STRUCT(rect2, f4, 7)
SHORT_ARGS_STRUCT(rect2i, n4, 8)
SHORT_ARGS_STRUCT(vector3, f3, 9)
SHORT_ARGS_STRUCT(vector3i, n3, 10)
SHORT_ARGS_STRUCT(transform2d, f6, 11)
SHORT_ARGS_STRUCT(vector4, f4, 12)
SHORT_ARGS_STRUCT(vector4i, n4, 13)
SHORT_ARGS_STRUCT(plane, f4, 14)
SHORT_ARGS_STRUCT(quaternion, f4, 15)
SHORT_ARGS_STRUCT(aabb, f6, 16)
SHORT_ARGS_STRUCT(basis, f9, 17)
SHORT_ARGS_STRUCT(transform3d, f12, 18)
SHORT_ARGS_STRUCT(projection, f16_, 19)
SHORT_ARGS_STRUCT(color, f4, 20)

_Bool bgd_arg_bool(u32 i) { const u8 *p = arg_at(i, K_BOOL); return p && *p; }
void bgd_ret_bool(_Bool v) { ret_plain(K_BOOL, &v, 1); }

void bgd_hold_begin(void) { here()->nholds = 0; }

static void hold_add(u64 id, void *ref) {
	thread *t = here();
	GROW(t->holds, t->nholds, t->cap_holds);
	t->holds[t->nholds].id = id;
	t->holds[t->nholds++].ref = ref;
}

void bgd_hold_obj(u64 id) {
	thread *t = here();
	if ((id & REFCOUNTED_BIT) && t->frame && t->frame->inst && t->frame->inst->id != id) hold_add(id, (void *)1);
}

void bgd_hold_slot(u64 h) { if (h) hold_add(h, 0); }

/* The object keeps exactly what was named since bgd_hold_begin. */
void bgd_hold_end(void) {
	thread *t = here();
	inst *in = t->frame ? t->frame->inst : 0;
	if (!in) return;
	part *p = t->frame->part;
	hold **list = p ? &p->holds : &in->holds;
	u32 *count = p ? &p->nholds : &in->nholds;
	u32 n = t->nholds;
	int same = n == *count;
	for (u32 i = 0; same && i < n; i++) same = t->holds[i].id == (*list)[i].id;
	if (same) return;
	hold *old = *list, *now = n ? allocate(sizeof(hold) * n) : 0;
	u32 nold = *count;
	for (u32 i = 0; i < n; i++) {
		now[i].id = t->holds[i].id;
		if (t->holds[i].ref) {
			void *object = object_get_instance_from_id(now[i].id);
			now[i].ref = object ? ref_take(object) : 0;
			if (!object) now[i].id = 0;
		} else slot_hold(now[i].id, 1);
	}
	*list = now;
	*count = n;
	release_holds(old, nold, in->pins != 0);
	if (old) mem_free2(old, 0);
}

static inst *running(u64 id) {
	for (frame *f = here()->frame; f; f = f->prev)
		if (f->inst && f->inst->id == id) return f->inst;
	return 0;
}

/* Whether a method of `cls` runs on this object, whose class is `cls` or extends it. */
_Bool bgd_part(u64 id, u32 cls) {
	inst *in = running(id);
	return in && !in->dead && in->busy && extends(in->cls, class_at(cls));
}

/* An empty box for the fields of `cls`, or 0. Each box has a place in a table of 65,536 and uses it up after a million
 * times, so signals take the same ones again. */
u64 bgd_part_spare(u32 cls) {
	uclass *c = class_at(cls);
	lock();
	u64 state = c && c->nspares ? c->spares[--c->nspares] : 0;
	unlock();
	return state;
}

/* Whether the box is kept for the next time. */
_Bool bgd_part_keep(u32 cls, u64 state) {
	uclass *c = class_at(cls);
	lock();
	int room = c && c->nspares < 16;
	if (room) c->spares[c->nspares++] = state;
	unlock();
	return room;
}

/* The running method lends its object to others until bgd_part_close: `state` holds the fields of `cls`. */
void bgd_part_open(u64 id, u32 cls, u64 state) {
	inst *in = running(id);
	if (!in) return;
	part *p = allocate(sizeof(part));
	p->prev = in->part;
	p->cls = class_at(cls);
	p->state = state;
	in->part = p;
	in->pins++;
	release(in);
}

/* Returns the state. */
u64 bgd_part_close(u64 id) {
	inst *in = running(id);
	if (!in || !in->part) return 0;
	if (in->npending || in->ready) OUTSIDE1(run_pending, in);
	take(in, 0);
	in->pins--;
	u64 state = in->part->state;
	if (in->dead) { /* a method that trapped meanwhile had the fields: this one stops as well */
		blood.drop(in->part->cls->index, state);
		state = 0;
	}
	part_drop(in);
	return state;
}

/* The box that holds the object's fields now: while a signal of it runs, they are in one of their own. */
u64 bgd_state(void) {
	frame *f = here()->frame;
	inst *in = f ? f->inst : 0;
	return !in ? 0 : in->part ? in->part->state : in->state;
}

#include "bgd_await.h"

/* ---- Callbacks from the engine --------------------------------------------------------------- */

static inst *inst_new(uclass *c, void *object) {
	inst *in = allocate(sizeof(inst));
	in->cls = c;
	in->object = object;
	in->id = object_get_instance_id(object);
	return in;
}

static void inst_start(inst *in) {
	thread *t = here();
	frame f;
	ZERO(&f, sizeof f);
	f.inst = in;
	take(in, 0);
	frame_push(t, &f);
	in->state = blood.create(in->cls->index, in->id);
	if (in->state == 1) {
		in->state = 0;
		in->dead = 1;
		fail2(in->cls->name, "new", "there is no room for another object: at most 65,535 of your classes can exist at once. This one gets no calls.");
	} else if (!in->state) report_trap(in, in->cls, "new", 0, trap_text());
	frame_pop(t, &f);
	release(in);
	umethod *init = hook_of(in->cls, H_INIT);
	if (init) {
		ZERO(&f, sizeof f);
		if (!enter(in, init, &f)) return;
	}
	if (in->npending) run_pending(in);
}

static GDExtensionObjectPtr on_create(void *data, GDExtensionBool notify_postinitialize) {
	uclass *c = data;
	void *object = classdb_construct_object3(&c->native_sn);
	inst *in = inst_new(c, object);
	object_set_instance(object, &c->sn, in);
	inst_start(in);
	if (notify_postinitialize) notify(object, 0);
	return object;
}

static GDExtensionClassInstancePtr on_recreate(void *data, GDExtensionObjectPtr object) {
	inst *in = inst_new(data, object);
	inst_start(in);
	return in;
}

static void on_free(void *data, GDExtensionClassInstancePtr p) {
	(void)data;
	inst *in = p;
	int mine = take(in, 0);
	if (!mine || in->pins) {
		in->gone = 1; /* finished when the running method returns */
		if (mine) release(in);
	} else inst_finish(in);
}

static void *on_get_virtual(void *data, GDExtensionConstStringNamePtr name, u32 hash) {
	(void)hash;
	/* StringNames are unique, so the same text is the same pointer. */
	for (uclass *c = data; c; c = c->parent)
		for (umethod *m = c->methods; m; m = m->next)
			if (m->is_virtual && m->sn == *(const u64 *)name) return m;
	return 0;
}

static void on_virtual(GDExtensionClassInstancePtr p, GDExtensionConstStringNamePtr name, void *data, const GDExtensionConstTypePtr *args, GDExtensionTypePtr ret) {
	(void)name;
	umethod *m = data;
	frame f;
	ZERO(&f, sizeof f);
	f.args = args;
	f.count = m->count;
	f.ret = m->has_ret ? ret : 0;
	ret_clear(m, f.ret);
	enter(p, m, &f);
}

static void on_ptrcall(void *data, GDExtensionClassInstancePtr p, const GDExtensionConstTypePtr *args, GDExtensionTypePtr ret) {
	umethod *m = data;
	frame f;
	ZERO(&f, sizeof f);
	f.args = args;
	f.count = m->count;
	f.ret = m->has_ret ? ret : 0;
	ret_clear(m, f.ret);
	if (m->is_static) enter_static(m, &f);
	else enter(p, m, &f);
}

static void on_call(void *data, GDExtensionClassInstancePtr p, const GDExtensionConstVariantPtr *args, GDExtensionInt n, GDExtensionVariantPtr ret, GDExtensionCallError *e) {
	umethod *m = data;
	e->error = GDEXTENSION_CALL_OK;
	if (n > m->count) { e->error = GDEXTENSION_CALL_ERROR_TOO_MANY_ARGUMENTS; e->expected = (i32)m->count; return; }
	if (n < m->required) { e->error = GDEXTENSION_CALL_ERROR_TOO_FEW_ARGUMENTS; e->expected = (i32)m->required; return; }
	if (!m->is_static && !p) { e->error = GDEXTENSION_CALL_ERROR_INSTANCE_IS_NULL; return; }
	const void *a[33];
	for (u32 i = 0; i < m->count; i++) {
		a[i] = i < n ? args[i] : &m->defaults[i - m->required];
		if (i >= n || m->kinds[i] == K_VARIANT) continue;
		u32 have = type_of(a[i]), want = m->kinds[i];
		if (have == want && want != K_OBJECT) continue;
		int ok = have == want || (want == K_OBJECT ? have == K_NIL : variant_can_convert_strict(have, want));
		if (ok && have == K_OBJECT && m->classes[i]) {
			void *object = object_get_instance_from_id(variant_get_object_instance_id(a[i]));
			const void *c[1] = { &m->classes[i] };
			u8 is = 1;
			if (object) object_method_bind_ptrcall(object_is_class, object, c, &is);
			ok = is;
		}
		if (!ok) {
			e->error = GDEXTENSION_CALL_ERROR_INVALID_ARGUMENT;
			e->argument = (i32)i;
			e->expected = (i32)want;
			return;
		}
	}
	frame f;
	ZERO(&f, sizeof f);
	f.args = a;
	f.count = m->count;
	f.args_are_variants = 1;
	f.ret = m->has_ret ? ret : 0;
	f.ret_is_variant = 1;
	if (m->is_static) enter_static(m, &f);
	else enter(p, m, &f);
}

/* Calls a hook such as _get if the class has it. True if it gave a result. */
static int hook(inst *in, u32 which, const void **args, void *ret, int ret_is_variant) {
	umethod *m = hook_of(in->cls, which);
	if (!m || in->dead) return 0;
	if (in->busy) return 0; /* its own code asks about itself: let the engine look elsewhere */
	frame f;
	ZERO(&f, sizeof f);
	f.args = args;
	f.count = m->count;
	f.ret = ret;
	f.ret_is_variant = (u8)ret_is_variant;
	enter(in, m, &f);
	return f.ret_flag;
}

static void on_notification(GDExtensionClassInstancePtr p, i32 what, GDExtensionBool reversed) {
	(void)reversed;
	inst *in = p;
	umethod *m = hook_of(in->cls, H_NOTIFICATION);
	if (!m) return;
	i64 w = what;
	const void *a[1] = { &w };
	frame f;
	ZERO(&f, sizeof f);
	f.args = a;
	f.count = 1;
	enter(in, m, &f);
}

static GDExtensionBool on_set(GDExtensionClassInstancePtr p, GDExtensionConstStringNamePtr name, GDExtensionConstVariantPtr v) {
	const void *a[2] = { name, v };
	u8 r = 0;
	return hook(p, H_SET, a, &r, 0) && r;
}

static GDExtensionBool on_get(GDExtensionClassInstancePtr p, GDExtensionConstStringNamePtr name, GDExtensionVariantPtr ret) {
	const void *a[1] = { name };
	return (GDExtensionBool)hook(p, H_GET, a, ret, 1);
}

static GDExtensionBool on_can_revert(GDExtensionClassInstancePtr p, GDExtensionConstStringNamePtr name) {
	const void *a[1] = { name };
	u8 r = 0;
	return hook(p, H_CAN_REVERT, a, &r, 0) && r;
}

static GDExtensionBool on_get_revert(GDExtensionClassInstancePtr p, GDExtensionConstStringNamePtr name, GDExtensionVariantPtr ret) {
	const void *a[1] = { name };
	return (GDExtensionBool)hook(p, H_GET_REVERT, a, ret, 1);
}

static void on_to_string(GDExtensionClassInstancePtr p, GDExtensionBool *valid, GDExtensionStringPtr out) {
	*valid = (GDExtensionBool)hook(p, H_TO_STRING, 0, out, 0);
}

static void info_clear(info *x) {
	destroy_of[K_NAME](&x->name);
	destroy_of[K_NAME](&x->cls);
	destroy_of[K_STRING](&x->hint_string);
}

static void infos_clear(thread *t) {
	while (t->ninfos) info_clear(&t->infos[--t->ninfos]);
}

static const GDExtensionPropertyInfo *on_property_list(GDExtensionClassInstancePtr p, u32 *count) {
	thread *t = here();
	*count = 0;
	u32 before = t->ninfos;
	if (before) return 0;
	hook(p, H_PROPERTY_LIST, 0, 0, 0);
	u32 n = t->ninfos;
	if (!n) return 0;
	info *list = allocate(sizeof(info) * n);
	GDExtensionPropertyInfo *out = allocate(sizeof(GDExtensionPropertyInfo) * n + sizeof(void *) * 2);
	*(info **)out = list; /* found again in on_free_property_list */
	GDExtensionPropertyInfo *items = (GDExtensionPropertyInfo *)((u8 *)out + sizeof(void *) * 2);
	for (u32 i = 0; i < n; i++) {
		list[i] = t->infos[i];
		items[i] = list[i].p;
		items[i].name = &list[i].name;
		items[i].class_name = &list[i].cls;
		items[i].hint_string = &list[i].hint_string;
	}
	t->ninfos = 0;
	*count = n;
	return items;
}

static void on_free_property_list(GDExtensionClassInstancePtr p, const GDExtensionPropertyInfo *items, u32 n) {
	(void)p;
	if (!items) return;
	void *block = (u8 *)items - sizeof(void *) * 2;
	info *list = *(info **)block;
	for (u32 i = 0; i < n; i++) info_clear(&list[i]);
	mem_free2(list, 0);
	mem_free2(block, 0);
}

/* ---- Registration, driven by the generated bgd_setup ------------------------------------------ */

static void keep_name(char *to, const char *p, u64 n) {
	if (n > 127) n = 127;
	COPY(to, p, n);
	to[n] = 0;
}

void bgd_reg_class(u32 index, u32 parent, u32 flags, const char *name, size_t n, const char *base, size_t bn, const char *native, size_t nn, const char *icon, size_t in) {
	uclass *c = allocate(sizeof(uclass));
	c->index = index;
	c->flags = flags;
	c->parent = parent == ~(u32)0 ? 0 : class_at(parent);
	keep_name(c->name, name, n);
	new_name(&c->sn, name, n);
	new_name(&c->parent_sn, base, bn);
	new_name(&c->native_sn, native, nn);
	c->next = classes;
	classes = c;
	u64 icon_path;
	new_string(&icon_path, icon, in);
	GDExtensionClassCreationInfo6 x;
	ZERO(&x, sizeof x);
	x.is_abstract = (flags & CLASS_ABSTRACT) != 0;
	x.is_exposed = 1;
	x.is_runtime = !(flags & (CLASS_TOOL | CLASS_EDITOR));
	x.icon_path = in ? &icon_path : 0;
	x.set_func = on_set;
	x.get_func = on_get;
	x.get_property_list_func = on_property_list;
	x.free_property_list_func = on_free_property_list;
	x.property_can_revert_func = on_can_revert;
	x.property_get_revert_func = on_get_revert;
	x.notification_func = on_notification;
	x.to_string_func = on_to_string;
	x.create_instance_func = on_create;
	x.free_instance_func = on_free;
	x.recreate_instance_func = on_recreate;
	x.get_virtual_call_data_func = on_get_virtual;
	x.call_virtual_with_data_func = on_virtual;
	x.class_userdata = c;
	classdb_register_extension_class6(library, &c->sn, &c->parent_sn, &x);
	destroy_of[K_STRING](&icon_path);
}

static void info_link(info *x) {
	x->p.name = &x->name;
	x->p.class_name = &x->cls;
	x->p.hint_string = &x->hint_string;
}

/* One result, argument or property. The next bgd_reg_* call uses all that were named. */
void bgd_reg_info(u32 kind, const char *name, size_t n, const char *cls, size_t cn, u32 hint, const char *hs, size_t hn, u32 usage, u32 meta) {
	thread *t = here();
	if (t->ninfos == t->cap_infos) {
		GROW(t->infos, t->ninfos, t->cap_infos);
		for (u32 i = 0; i < t->ninfos; i++) info_link(&t->infos[i]);
	}
	info *x = &t->infos[t->ninfos++];
	ZERO(x, sizeof *x);
	new_name(&x->name, name, n);
	new_name(&x->cls, cls, cn);
	new_string(&x->hint_string, hs, hn);
	x->p.type = kind == K_VARIANT ? K_NIL : kind;
	x->p.hint = hint;
	x->p.usage = usage | (kind == K_VARIANT ? 1u << 17 : 0); /* PROPERTY_USAGE_NIL_IS_VARIANT */
	x->meta = meta;
	info_link(x);
}

/* With METHOD_RET, the first info is the result. The defaults are the Variants pushed last. */
void bgd_reg_method(u32 cls, u32 id, u32 flags, u32 defaults, const char *name, size_t n) {
	thread *t = here();
	uclass *c = class_at(cls);
	umethod *m = allocate(sizeof(umethod));
	u32 has_ret = flags & METHOD_RET ? 1 : 0;
	m->owner = c;
	m->id = id;
	m->is_virtual = (flags & METHOD_VIRTUAL) != 0;
	m->is_static = (flags & METHOD_STATIC) != 0;
	m->has_ret = (u8)has_ret;
	m->waits = (flags & METHOD_WAITS) != 0;
	if (has_ret) m->ret_kind = t->infos[0].p.usage & (1u << 17) ? K_VARIANT : (u8)t->infos[0].p.type;
	m->count = t->ninfos - has_ret;
	if (m->count > 32) m->count = 32;
	m->required = m->count - defaults;
	keep_name(m->name, name, n);
	new_name(&m->sn, name, n);
	GDExtensionPropertyInfo args[33];
	GDExtensionClassMethodArgumentMetadata metas[33];
	void *default_ptrs[33];
	for (u32 i = 0; i < m->count; i++) {
		info *x = &t->infos[i + has_ret];
		args[i] = x->p;
		metas[i] = x->meta;
		m->kinds[i] = x->p.usage & (1u << 17) ? K_VARIANT : (u8)x->p.type;
		if (m->kinds[i] == K_OBJECT) val_copy(K_NAME, &m->classes[i], &x->cls);
	}
	for (u32 i = 0; i < defaults; i++) {
		variant_new_copy(&m->defaults[i], &t->cells[t->top - defaults + i].v);
		default_ptrs[i] = &m->defaults[i];
	}
	pop_to(t, t->top - defaults);
	m->next = c->methods;
	c->methods = m;
	if (m->is_virtual)
		for (u32 i = 0; i < HOOKS; i++) if (same_text(m->name, HOOK_NAMES[i])) c->hooks[i] = m;
	if (!m->is_virtual) {
		GDExtensionClassMethodInfo x;
		ZERO(&x, sizeof x);
		x.name = &m->sn;
		x.method_userdata = m;
		x.call_func = on_call;
		x.ptrcall_func = on_ptrcall;
		x.method_flags = GDEXTENSION_METHOD_FLAGS_DEFAULT | (m->is_static ? GDEXTENSION_METHOD_FLAG_STATIC : 0) | (flags & METHOD_CONST ? GDEXTENSION_METHOD_FLAG_CONST : 0);
		x.has_return_value = m->has_ret;
		x.return_value_info = has_ret ? &t->infos[0].p : 0;
		x.return_value_metadata = has_ret ? t->infos[0].meta : 0;
		x.argument_count = m->count;
		x.arguments_info = args;
		x.arguments_metadata = metas;
		x.default_argument_count = defaults;
		x.default_arguments = default_ptrs;
		classdb_register_extension_class_method(library, &c->sn, &x);
	}
	infos_clear(t);
}

void bgd_reg_property(u32 cls, const char *setter, size_t sn, const char *getter, size_t gn) {
	thread *t = here();
	u64 s, g;
	new_name(&s, setter, sn);
	new_name(&g, getter, gn);
	classdb_register_extension_class_property(library, &class_at(cls)->sn, &t->infos[0].p, &s, &g);
	destroy_of[K_NAME](&s);
	destroy_of[K_NAME](&g);
	infos_clear(t);
}

void bgd_reg_group(u32 cls, u32 level, const char *name, size_t n, const char *prefix, size_t pn) {
	u64 s, p;
	new_string(&s, name, n);
	new_string(&p, prefix, pn);
	(level ? classdb_register_extension_class_property_subgroup : classdb_register_extension_class_property_group)(library, &class_at(cls)->sn, &s, &p);
	destroy_of[K_STRING](&s);
	destroy_of[K_STRING](&p);
}

void bgd_reg_signal(u32 cls, const char *name, size_t n) {
	thread *t = here();
	u64 s;
	GDExtensionPropertyInfo args[t->ninfos + 1];
	for (u32 i = 0; i < t->ninfos; i++) args[i] = t->infos[i].p;
	new_name(&s, name, n);
	classdb_register_extension_class_signal(library, &class_at(cls)->sn, &s, args, t->ninfos);
	destroy_of[K_NAME](&s);
	infos_clear(t);
}

void bgd_reg_const(u32 cls, const char *group, size_t gn, const char *name, size_t n, i64 v, _Bool bits) {
	u64 g, s;
	new_name(&g, group, gn);
	new_name(&s, name, n);
	classdb_register_extension_class_integer_constant(library, &class_at(cls)->sn, &g, &s, v, bits);
	destroy_of[K_NAME](&g);
	destroy_of[K_NAME](&s);
}

/* Node.rpc_config(method, { rpc_mode, call_local, transfer_mode, channel }) for a new object. */
void bgd_reg_rpc(u64 id, const char *name, size_t n, u32 mode, _Bool local, u32 transfer, u32 channel) {
	static const char *const KEYS[4] = { "rpc_mode", "call_local", "transfer_mode", "channel" };
	i64 ints[4] = { mode, local, transfer, channel };
	u64 dict, method;
	value v;
	void *object = object_get_instance_from_id(id);
	if (!object) return;
	make_empty[K_DICT](&dict, 0);
	for (u32 i = 0; i < 4; i++) {
		u64 s;
		value key;
		new_string(&s, KEYS[i], length_of(KEYS[i]));
		from_type[K_STRING](&key, &s);
		void *at = dictionary_operator_index(&dict, &key);
		u8 b = local;
		variant_destroy(at);
		if (i == 1) from_type[K_BOOL](at, &b);
		else from_type[K_INT](at, &ints[i]);
		variant_destroy(&key);
		destroy_of[K_STRING](&s);
	}
	from_type[K_DICT](&v, &dict);
	new_name(&method, name, n);
	const void *a[2] = { &method, &v };
	object_method_bind_ptrcall(node_rpc_config, object, a, 0);
	destroy_of[K_NAME](&method);
	variant_destroy(&v);
	destroy_of[K_DICT](&dict);
}

/* ---- Start and stop -------------------------------------------------------------------------- */

static void on_initialize(void *data, GDExtensionInitializationLevel level) {
	(void)data;
	if (level != GDEXTENSION_INITIALIZATION_SCENE && level != GDEXTENSION_INITIALIZATION_EDITOR) return;
	thread *t = here();
	frame f;
	ZERO(&f, sizeof f);
	frame_push(t, &f);
	if (blood.setup(level) != 1) fail_in("registering the Blood classes failed", 0);
	frame_pop(t, &f);
	if (level == GDEXTENSION_INITIALIZATION_EDITOR)
		for (uclass *c = classes; c; c = c->next)
			if (c->flags & CLASS_PLUGIN) editor_add_plugin(&c->sn);
}

i64 bgd_live_slots(void);

static void on_deinitialize(void *data, GDExtensionInitializationLevel level) {
	(void)data;
	u32 editor = level == GDEXTENSION_INITIALIZATION_EDITOR ? CLASS_EDITOR : 0;
	if (!editor && level != GDEXTENSION_INITIALIZATION_SCENE) return;
	/* Newest first, so children go before their parents. */
	for (uclass **at = &classes; *at;) {
		uclass *c = *at;
		if ((c->flags & CLASS_EDITOR) != editor) { at = &c->next; continue; }
		if (c->flags & CLASS_PLUGIN) editor_remove_plugin(&c->sn);
		while (c->nspares) blood.drop(c->index, c->spares[--c->nspares]);
		classdb_unregister_extension_class(library, &c->sn);
		*at = c->next;
		for (umethod *m = c->methods; m;) {
			umethod *next = m->next;
			for (u32 i = 0; i < m->count - m->required; i++) variant_destroy(&m->defaults[i]);
			for (u32 i = 0; i < m->count; i++) if (m->classes[i]) destroy_of[K_NAME](&m->classes[i]);
			destroy_of[K_NAME](&m->sn);
			mem_free2(m, 0);
			m = next;
		}
		destroy_of[K_NAME](&c->sn);
		destroy_of[K_NAME](&c->parent_sn);
		destroy_of[K_NAME](&c->native_sn);
		mem_free2(c, 0);
	}
	if (editor || classes) return;
	/* A hot reload loads the library anew, so leave nothing behind. */
	names_clear();
	idle_clear();
	if (!bgd_live_slots())
		for (u32 i = 0; i < MAX_CHUNKS && chunks[i]; i++) { mem_free2(chunks[i], 0); chunks[i] = 0; }
	if (!chunks[0]) slot_count = slot_free = 0;
	thread *t = here();
	if (!t->frame) thread_clear(t);
}

static GDExtensionPtrBuiltInMethod builtin(u32 kind, const char *name, i64 hash) {
	u64 s;
	new_name(&s, name, length_of(name));
	GDExtensionPtrBuiltInMethod f = variant_get_ptr_builtin_method(kind, &s, hash);
	destroy_of[K_NAME](&s);
	return f;
}

u8 bgd_init(u64 get_proc, u64 lib, u64 init, u64 setup, u64 create, u64 drop, u64 call, u64 wait, u64 trap_code, u64 trap_msg) {
	GDExtensionInterfaceGetProcAddress get = (GDExtensionInterfaceGetProcAddress)get_proc;
	int missing = 0;
	/* print_error is there in every version, so it can say what is not. */
	GDExtensionInterfacePrintError say = (GDExtensionInterfacePrintError)get("print_error");
#define X(T, n) \
	n = (GDExtensionInterface##T)get(#n); \
	if (!n) { missing = 1; say("Blood needs Godot 4.7 or newer: the engine has no " #n, "bgd_init", "blood", 0, 0); }
	ENGINE_FUNCTIONS(X)
#undef X
	if (missing) return 0;
	library = (void *)lib;
	main_thread = here();
	for (u32 k = 1; k < K_VARIANT; k++) {
		from_type[k] = get_variant_from_type_constructor(k);
		to_type[k] = get_variant_to_type_constructor(k);
		inner_of[k] = variant_get_ptr_internal_getter(k);
		if (!owns(k)) continue;
		make_empty[k] = variant_get_ptr_constructor(k, 0);
		make_copy[k] = variant_get_ptr_constructor(k, 1);
		destroy_of[k] = variant_get_ptr_destructor(k);
	}
	static const u8 SMALL[] = { K_INT, K_BOOL, K_FLOAT, 5, 6, 7, 8, 9, 10, 12, 13, 14, 15, 20, K_RID };
	for (u32 i = 0; i < sizeof SMALL; i++) {
		u32 k = SMALL[i];
		value v, x;
		ZERO(&v, sizeof v);
		ZERO(&x, sizeof x);
		for (u32 j = 0; j < SIZE[k]; j++) x.bytes[j] = (u8)(j + 1);
		from_type[k](&v, &x);
		inside[k] = (u32)v.word[0] == k && !__builtin_memcmp(&v.word[1], &x, SIZE[k]) && (k == K_INT || inside[K_INT]);
	}
	names_over = 0;
	string_from_name = variant_get_ptr_constructor(K_STRING, 2);
	string_from_path = variant_get_ptr_constructor(K_STRING, 3);
	path_from_string = variant_get_ptr_constructor(K_PATH, 2);
	for (u32 k = K_BYTES; k < K_VARIANT; k++) {
		packed_size[k] = builtin(k, "size", BGD_HASH_PACKED_SIZE);
		packed_resize[k] = builtin(k, "resize", BGD_HASH_PACKED_RESIZE);
		if (!packed_size[k] || !packed_resize[k]) { fail_in("this Godot version changed the packed arrays; run `bgd api` for your version", 0); return 0; }
	}
	object_notification = method_bind("Object", "notification", BGD_HASH_NOTIFICATION);
	object_is_class = method_bind("Object", "is_class", BGD_HASH_IS_CLASS);
	object_call_deferred = method_bind("Object", "call_deferred", BGD_HASH_CALL_DEFERRED);
#ifdef BGD_AWAIT
	object_connect = method_bind("Object", "connect", BGD_HASH_CONNECT);
	object_disconnect = method_bind("Object", "disconnect", BGD_HASH_DISCONNECT);
	object_is_connected = method_bind("Object", "is_connected", BGD_HASH_IS_CONNECTED);
	callable_call_deferred = builtin(K_CALLABLE, "call_deferred", BGD_HASH_CALLABLE_CALL_DEFERRED);
	if (!object_connect || !object_disconnect || !object_is_connected || !callable_call_deferred) return 0;
	detours();
#endif
	if (!object_notification || !object_is_class || !object_call_deferred) return 0;
	blood.setup = (void *)setup;
	blood.create = (void *)create;
	blood.drop = (void *)drop;
	blood.call = (void *)call;
	blood.wait = (void *)wait;
	blood.trap_code = (void *)trap_code;
	blood.trap_msg = (void *)trap_msg;
	GDExtensionInitialization *x = (void *)init;
	x->minimum_initialization_level = GDEXTENSION_INITIALIZATION_SCENE;
	x->initialize = on_initialize;
	x->deinitialize = on_deinitialize;
	return 1;
}

/* Blood defines these in a library. The program that `bgd test` builds has none, and needs none. */
__attribute__((weak)) i32 blood_last_trap_code(void) { return 0; }
__attribute__((weak)) const char *blood_last_trap_msg(void) { return ""; }

#ifdef _WIN32
/* Blood's runtime asks Windows to call it when a thread ends, and never takes that back. Godot unloads this
 * library before its threads end, and Windows would then call into nothing. So the request passes through
 * here (the linker prefers this FlsAlloc to the one of kernel32) and is cancelled when the library goes. */
__declspec(dllimport) void *__stdcall GetModuleHandleA(const char *name);
__declspec(dllimport) void *__stdcall GetProcAddress(void *module, const char *name);
__declspec(dllimport) int __stdcall FlsFree(u32 index);

static u32 fls_index[8];
static u32 fls_count;

u32 __stdcall FlsAlloc(void *callback) {
	u32(__stdcall * real)(void *) = (u32(__stdcall *)(void *))GetProcAddress(GetModuleHandleA("kernel32.dll"), "FlsAlloc");
	u32 index = real(callback);
	u32 at = index == ~(u32)0 ? 8 : __atomic_fetch_add(&fls_count, 1, __ATOMIC_RELAXED);
	if (at < 8) fls_index[at] = index;
	return index;
}

int __stdcall DllMain(void *module, u32 reason, void *process_ends) {
	(void)module;
	if (reason == 0 && !process_ends) /* DLL_PROCESS_DETACH */
		for (u32 i = 0; i < 8 && i < fls_count; i++) FlsFree(fls_index[i]);
	return 1;
}
#endif

/* Used by the first bgd_reg_rpc: Node does not exist yet when the library starts. */
_Bool bgd_rpc_ready(void) {
	if (!node_rpc_config) node_rpc_config = method_bind("Node", "rpc_config", BGD_HASH_RPC_CONFIG);
	return node_rpc_config != 0;
}

/* Looks up everything in the tables. Returns how many are missing; names each one. For the tests. */
i64 bgd_verify(void) {
	i64 missing = 0;
	for (u32 i = 0; i < bgd_method_count; i++) if (!method_at(i)) missing++;
	for (u32 i = 0; i < bgd_builtin_count; i++)
		if (!builtin(bgd_builtins[i].type, bgd_builtins[i].name, bgd_builtins[i].hash)) { missing++; fail2("built-in", bgd_builtins[i].name, "missing"); }
	for (u32 i = 0; i < bgd_utility_count; i++) {
		u64 s;
		new_name(&s, bgd_utilities[i].name, length_of(bgd_utilities[i].name));
		if (!variant_get_ptr_utility_function(&s, bgd_utilities[i].hash)) { missing++; fail2("GD", bgd_utilities[i].name, "missing"); }
		destroy_of[K_NAME](&s);
	}
	return missing;
}

/* How many references and slots Blood holds now. For the tests, which check that nothing leaks. */
i64 bgd_live_slots(void) {
	i64 n = 0;
	lock();
	for (u32 i = 0; i < slot_count; i++) n += chunks[i / CHUNK][i % CHUNK].live;
	unlock();
	return n;
}
