/* Methods that wait (`needs { Godot, Await }`). A part of bgd_shim.c.
 *
 * Such a method runs on a stack of its own, a fiber of Windows. At a wait it puts the object's fields back, and the
 * stack is left as it is; when the signal comes, it goes on there, in a new frame of the engine callback that brought
 * the signal. Only Blood code runs on such a stack: calls to the engine go back to the thread's own one.
 *
 * Blood's runtime keeps per thread which exported functions run, for its traps. So each of these stacks has its own copy
 * of this library's thread data. Only the cache of free memory goes along from one to the other: BGD_AWAIT lists where
 * it is in the Blood that builds the project, or is 0 if that is not known. Then every stack has a cache of its own,
 * of about a megabyte.
 *
 * All of this runs on the main thread. Signals that other threads emit are handed over to it, with the list `woken`, which it
 * looks at in every frame. What both sides touch (`x->in`, `x->ticket`, the list of an object's fibers) changes under `lock`.
 */
#ifndef BGD_AWAIT

static i32 fiber_start(thread *t, inst *in, umethod *m) { (void)t; (void)in; (void)m; return 1; }
static int fiber_next(inst *in) { in->ready = 0; return 1; }
static void fibers_end(inst *in) { (void)in; }
static void idle_clear(void) {}

#else
#if !defined(_WIN32) || !defined(__x86_64__)
#error "methods that wait (`needs { Await }`) work only on Windows x86_64 so far; use a timer and a second method instead"
#endif

__declspec(dllimport) int __stdcall IsThreadAFiber(void);
__declspec(dllimport) void *__stdcall ConvertThreadToFiberEx(void *data, u32 flags);
__declspec(dllimport) void *__stdcall CreateFiberEx(u64 commit, u64 reserve, u32 flags, void(__stdcall *start)(void *), void *data);
__declspec(dllimport) void __stdcall SwitchToFiber(void *fiber);
__declspec(dllimport) void __stdcall DeleteFiber(void *fiber);

enum { FIBER_FLOATS = 1, FIBER_COMMIT = 4 << 10, FIBER_STACK = 8 << 20, MAX_IDLE = 256 };
enum { F_ENDED, F_RUNS, F_WAITS, F_READY };

/* What the Callable knows that is connected to the signal. It can outlive the wait. A method that waits for the same signal
 * again keeps its connection from then on (`stays`), and `armed` says whether it waits now. */
typedef struct { struct fiber *x; u32 refs; u8 armed, stays; } ticket;

typedef struct fiber {
	struct fiber *next;  /* of the same object, or of the idle ones */
	struct fiber *woken; /* in the list below */
	inst *in; /* 0: another thread has freed the object */
	u64 object; /* its instance id */
	umethod *m;
	void *stack, *back;
	void *block, *data; /* the copy of the thread data */
	const void *job; /* what the thread's own stack has to call for it */
	u64 a[6];
	u32 held; /* the class whose fields the method has */
	u8 state, cancel, begun, came, queued, probes; /* came: the signal, before the method got to wait */
	ticket *ticket;
	value probe; /* a Callable equal to the connected one of a ticket that `stays`, to ask whether it still is connected */
	u64 source, signal; /* an instance id and a StringName, of the last wait as well */
	char text[64]; /* the signal's name, or nothing if it is longer */
	u32 ntext;
	value *args; /* Variants: what came with the signal */
	u32 nargs;
	void **refs;
	u64 *slots;
	u32 nrefs, nslots;
	i32 rc;
} fiber;

static GDExtensionMethodBindPtr object_connect, object_disconnect, object_is_connected;
static GDExtensionPtrBuiltInMethod callable_call_deferred; /* bgd_init looks it up; not needed any more */
static fiber *idle, *woken, *woken_last; /* woken: to go on or to end, by other threads, the first one first; under `lock` */
static u32 idle_count;
typedef struct { void (*startup)(void); void (*shutdown)(void); void (*frame)(void); } loop_callbacks; /* since Godot 4.5 */
static void (*set_loop_callbacks)(void *library, const loop_callbacks *);
static void fiber_cancel(fiber *x);

/* ---- Stacks ---- */

typedef struct { u64 start, end, index, callbacks; u32 zeros, flags; } tls_directory;
extern const tls_directory _tls_used;
extern u32 _tls_index;
extern TLS u64 __blood_rt_tls[64];

static void **data_slot(void) {
	void ***all;
	__asm__ volatile("movq %%gs:0x58, %0" : "=r"(all));
	return (void **)&all[_tls_index];
}

static void *this_stack(void) {
	void *p;
	__asm__ volatile("movq %%gs:0x20, %0" : "=r"(p));
	return p;
}

static void move_cache(void *from, void *to) {
	static const u32 WORDS[] = { BGD_AWAIT };
	/* The place of Blood's block is the same in every copy. */
	u64 at = (u64)__blood_rt_tls - (u64)*data_slot();
	for (u32 i = 0; i < sizeof WORDS / sizeof *WORDS; i++) {
		if (!WORDS[i]) continue;
		u64 *a = (u64 *)((u8 *)from + at + WORDS[i]), *b = (u64 *)((u8 *)to + at + WORDS[i]);
		*b = *a;
		*a = 0;
	}
}

static void detour(int on);

/* Runs the method until it waits or ends. What it asks of the engine is done here, on the thread's own stack. */
static void go(thread *t, fiber *x) {
	typedef u64 (*six)(u64, u64, u64, u64, u64, u64);
	fiber *outer = t->fiber;
	x->back = this_stack();
	x->state = F_RUNS;
	for (;;) {
		void *own = *data_slot();
		t->fiber = x;
		move_cache(own, x->data);
		*data_slot() = x->data;
		detour(1);
		SwitchToFiber(x->stack);
		detour(0);
		*data_slot() = own; /* Windows may have moved the slots meanwhile */
		move_cache(x->data, own);
		t->fiber = outer;
		if (!x->job) return;
		x->a[0] = ((six)x->job)(x->a[0], x->a[1], x->a[2], x->a[3], x->a[4], x->a[5]);
		x->job = 0;
	}
}

/* Calls a function of the engine that may run anybody's code. That needs the stack that the thread began with: the
 * engine's code may take much of it, and .NET does not work on another one. All arguments and results that these
 * functions have fit into a register. */
static u64 outside(const void *f, u64 a, u64 b, u64 c, u64 d, u64 e, u64 g) {
	typedef u64 (*six)(u64, u64, u64, u64, u64, u64);
	thread *t = me(); /* none on a thread that has not run any Blood yet */
	fiber *x = t ? t->fiber : 0;
	if (!x) return ((six)f)(a, b, c, d, e, g);
	u64 all[6] = { a, b, c, d, e, g };
	COPY(x->a, all, sizeof all);
	x->job = f;
	SwitchToFiber(x->back);
	return x->a[0];
}

static struct {
	GDExtensionInterfaceObjectMethodBindPtrcall ptrcall;
	GDExtensionInterfaceObjectMethodBindCall call;
	GDExtensionInterfaceObjectDestroy destroy;
	GDExtensionInterfaceVariantDestroy variant;
	GDExtensionInterfacePrintErrorWithMessage error, warning;
	GDExtensionInterfaceRefSetObject ref;
	void *construct;
	GDExtensionPtrDestructor of[K_VARIANT + 1];
} direct;

#define W(x) ((u64)(x))
static void out_ptrcall(GDExtensionMethodBindPtr m, GDExtensionObjectPtr o, const GDExtensionConstTypePtr *a, GDExtensionTypePtr r) { outside(direct.ptrcall, W(m), W(o), W(a), W(r), 0, 0); }
static void out_call(GDExtensionMethodBindPtr m, GDExtensionObjectPtr o, const GDExtensionConstVariantPtr *a, GDExtensionInt n, GDExtensionUninitializedVariantPtr r, GDExtensionCallError *e) {
	outside(direct.call, W(m), W(o), W(a), W(n), W(r), W(e));
}
static void out_destroy(GDExtensionObjectPtr o) { outside(direct.destroy, W(o), 0, 0, 0, 0, 0); }
static void out_ref(GDExtensionRefPtr r, GDExtensionObjectPtr o) { outside(direct.ref, W(r), W(o), 0, 0, 0, 0); }
static void out_variant(GDExtensionVariantPtr v) { outside(direct.variant, W(v), 0, 0, 0, 0, 0); }
static void out_error(const char *a, const char *b, const char *c, const char *d, i32 line, GDExtensionBool e) { outside(direct.error, W(a), W(b), W(c), W(d), W(line), W(e)); }
static void out_warning(const char *a, const char *b, const char *c, const char *d, i32 line, GDExtensionBool e) { outside(direct.warning, W(a), W(b), W(c), W(d), W(line), W(e)); }
static void *out_construct(GDExtensionConstStringNamePtr name) { return (void *)outside(direct.construct, W(name), 0, 0, 0, 0, 0); }
#define OUT_OF(kind) static void out_of_##kind(GDExtensionTypePtr p) { outside(direct.of[kind], W(p), 0, 0, 0, 0, 0); }
OUT_OF(K_CALLABLE) OUT_OF(K_SIGNAL) OUT_OF(K_DICT) OUT_OF(K_ARRAY)

/* The detours are only in place while such a method runs, so that all other calls take the straight way. Another thread that
 * comes by meanwhile finds no fiber of its own in `outside` and goes on directly. */
#define DETOURS(X) \
	X(object_method_bind_ptrcall, direct.ptrcall, out_ptrcall) X(object_method_bind_call, direct.call, out_call) \
	X(object_destroy, direct.destroy, out_destroy) X(ref_set_object, direct.ref, out_ref) X(variant_destroy, direct.variant, out_variant) \
	X(print_error_with_message, direct.error, out_error) X(print_warning_with_message, direct.warning, out_warning) \
	X(classdb_construct_object3, *(__typeof__(classdb_construct_object3) *)&direct.construct, (__typeof__(classdb_construct_object3))out_construct) \
	X(destroy_of[K_CALLABLE], direct.of[K_CALLABLE], out_of_K_CALLABLE) X(destroy_of[K_SIGNAL], direct.of[K_SIGNAL], out_of_K_SIGNAL) \
	X(destroy_of[K_DICT], direct.of[K_DICT], out_of_K_DICT) X(destroy_of[K_ARRAY], direct.of[K_ARRAY], out_of_K_ARRAY)

static void detours(void) { /* once, when the library starts */
#define KEEP(real, kept, own) kept = real;
	DETOURS(KEEP)
}
static void detour(int on) {
#define TURN(real, kept, own) __atomic_store_n(&(real), on ? own : kept, __ATOMIC_RELAXED);
	DETOURS(TURN)
}

static void __stdcall fiber_main(void *p) {
	fiber *x = p;
	for (;;) {
		x->rc = blood.wait(x->in->cls->index, x->m->owner->index, x->m->id);
		if (x->rc != 1 && !x->cancel) {
			const char *s = trap_text();
			u32 n = 0;
			while (s && s[n] && n < sizeof fiber_trap - 1) { fiber_trap[n] = s[n]; n++; }
			fiber_trap[n] = 0;
		}
		x->state = F_ENDED;
		SwitchToFiber(x->back);
	}
}

static fiber *fiber_new(thread *t) {
	fiber *x = idle;
	if (x) { idle = x->next; idle_count--; return x; }
	if (!IsThreadAFiber() && !ConvertThreadToFiberEx(0, FIBER_FLOATS)) return 0;
	u64 given = _tls_used.end - _tls_used.start, all = given + _tls_used.zeros;
	x = allocate(sizeof *x);
	x->block = allocate(all + 64);
	x->data = (void *)(((u64)x->block + 63) & ~(u64)63);
	COPY(x->data, (const void *)_tls_used.start, given);
	*(thread **)((u8 *)x->data + ((u8 *)&home - (u8 *)*data_slot())) = t;
	x->stack = CreateFiberEx(FIBER_COMMIT, FIBER_STACK, FIBER_FLOATS, fiber_main, x);
	if (!x->stack) { mem_free2(x->block, 0); mem_free2(x, 0); return 0; }
	return x;
}

/* Blood asked Windows to call it when a stack goes. It then has to find that stack's data. */
static void fiber_delete(fiber *x) {
	void **slot = data_slot(), *before = *slot;
	*slot = x->data;
	DeleteFiber(x->stack);
	*data_slot() = before;
	mem_free2(x->block, 0);
	mem_free2(x, 0);
}

static void idle_clear(void) { /* when the library goes */
	const loop_callbacks none = { 0, 0, 0 };
	if (set_loop_callbacks) set_loop_callbacks(library, &none);
	set_loop_callbacks = 0;
	while (woken) fiber_cancel(woken);
	while (idle) { fiber *x = idle; idle = x->next; fiber_delete(x); }
	idle_count = 0;
}

/* ---- Waiting ---- */

static void args_clear(fiber *x) {
	for (u32 i = 0; i < x->nargs; i++) variant_destroy(&x->args[i]);
	if (x->args) mem_free2(x->args, 0);
	x->args = 0;
	x->nargs = 0;
}

static void signal_clear(fiber *x) {
	if (x->signal) destroy_of[K_NAME](&x->signal);
	x->signal = x->source = 0;
	x->ntext = 0;
}

/* What the method's variables refer to belongs to the frame that runs it, and to the fiber while it waits. */
static void keep_things(thread *t, frame *f, fiber *x) {
	x->nrefs = t->nrefs - f->refs;
	x->nslots = t->nslots - f->slots;
	if (x->nrefs) { x->refs = allocate(sizeof(void *) * x->nrefs); COPY(x->refs, t->refs + f->refs, sizeof(void *) * x->nrefs); }
	if (x->nslots) { x->slots = allocate(sizeof(u64) * x->nslots); COPY(x->slots, t->slots + f->slots, sizeof(u64) * x->nslots); }
	t->nrefs = f->refs;
	t->nslots = f->slots;
}

static void give_things(thread *t, fiber *x) {
	for (u32 i = 0; i < x->nrefs; i++) frame_owns(t, x->refs[i]);
	for (u32 i = 0; i < x->nslots; i++) { GROW(t->slots, t->nslots, t->cap_slots); t->slots[t->nslots++] = x->slots[i]; }
	if (x->refs) mem_free2(x->refs, 0);
	if (x->slots) mem_free2(x->slots, 0);
	x->refs = 0;
	x->slots = 0;
	x->nrefs = x->nslots = 0;
}

static void on_ticket_gone(void *data);
static void new_callable(value *to, ticket *k, u64 object, GDExtensionCallableCustomCall call, GDExtensionCallableCustomFree gone);
static void on_signal(void *data, const GDExtensionConstVariantPtr *args, GDExtensionInt n, GDExtensionVariantPtr ret, GDExtensionCallError *e);

/* Takes the connection back, if there still is one. */
static void detach(fiber *x) {
	lock();
	ticket *k = x->ticket;
	x->ticket = 0;
	if (k) { k->x = 0; k->armed = 0; k->refs++; }
	unlock();
	if (x->probes) destroy_of[K_CALLABLE](&x->probe);
	x->probes = 0;
	if (!k) return;
	value c;
	new_callable(&c, k, x->object, on_signal, on_ticket_gone);
	void *source = object_get_instance_from_id(x->source);
	const void *a[2] = { &x->signal, &c };
	u8 yes = 0;
	if (source) object_method_bind_ptrcall(object_is_connected, source, a, &yes);
	if (yes) object_method_bind_ptrcall(object_disconnect, source, a, 0);
	destroy_of[K_CALLABLE](&c);
}

/* Under `lock`. */
static void unqueue(fiber *x) {
	fiber *before = 0;
	if (x->queued)
		for (fiber *w = woken; w; before = w, w = w->woken)
			if (w == x) {
				if (before) before->woken = x->woken;
				else woken = x->woken;
				if (woken_last == x) woken_last = before;
				break;
			}
	x->queued = 0;
}

/* Lets the method run until it waits or ends. Returns 1 unless it trapped. */
static i32 fiber_run(thread *t, fiber *x) {
	go(t, x);
	if (x->state == F_WAITS) return 1;
	i32 rc = x->cancel ? 1 : x->rc;
	lock();
	if (x->in)
		for (fiber **at = &x->in->fibers; *at; at = &(*at)->next)
			if (*at == x) { *at = x->next; break; }
	x->in = 0;
	unlock();
	detach(x); /* from here on no signal can queue it */
	lock();
	unqueue(x);
	unlock();
	args_clear(x);
	signal_clear(x);
	x->cancel = 0;
	if (idle_count < MAX_IDLE) { x->next = idle; idle = x; idle_count++; }
	else fiber_delete(x);
	return rc;
}

static i32 fiber_start(thread *t, inst *in, umethod *m) {
	fiber *x = fiber_new(t);
	if (!x) { fail2(m->owner->name, m->name, "there is no memory for another method that waits; the call is left out"); return 1; }
	x->object = in->id;
	x->m = m;
	lock();
	x->in = in;
	x->next = in->fibers;
	in->fibers = x;
	unlock();
	return fiber_run(t, x);
}

/* ---- Signals ---- */

static void new_callable(value *to, ticket *k, u64 object, GDExtensionCallableCustomCall call, GDExtensionCallableCustomFree gone) { /* with a `refs` that is already counted */
	GDExtensionCallableCustomInfo2 x;
	ZERO(&x, sizeof x);
	x.callable_userdata = k;
	x.token = library;
	x.object_id = object;
	x.call_func = call;
	x.free_func = gone;
	callable_custom_create2(to, &x);
}

/* Under `lock`: the main thread takes care of it in its next frame. */
static void wake_later(fiber *x) {
	if (x->queued) return;
	x->queued = 1;
	x->woken = 0;
	if (woken) woken_last->woken = x;
	else woken = x;
	woken_last = x;
}

/* Ends a method that waits. Its variables' references are released; it runs no more code of the user. */
static void fiber_cancel(fiber *x) {
	thread *t = here();
	frame f;
	lock();
	if (x->ticket) x->ticket->armed = 0;
	unqueue(x);
	if (x->state == F_READY && x->in && x->in->ready) x->in->ready--;
	x->state = F_WAITS;
	unlock();
	ZERO(&f, sizeof f);
	frame_push(t, &f);
	give_things(t, x);
	detach(x);
	x->cancel = 1;
	fiber_run(t, x);
	frame_pop(t, &f);
}

/* Lets a method go on whose signal has come. Returns 0 if its object is gone. If the object is in use on another thread, it waits
 * for that; if a method further out on this thread has it, the fiber goes on when that lets go of it. */
static int fiber_resume(fiber *x) {
	inst *in;
	u64 start = 0;
	for (u32 turn = 0;; turn++) {
		int mine = 0, theirs = 0, later = 0;
		lock(); /* as long as x->in is there, the object's data is */
		in = x->in;
		if (in) {
			if (!__atomic_exchange_n(&in->busy, 1, __ATOMIC_ACQUIRE)) {
				__atomic_store_n(&in->owner, (void *)me(), __ATOMIC_RELAXED);
				mine = 1;
				unqueue(x); /* another thread may have left it to the next frame in the meantime */
				if (x->state == F_READY && in->ready) in->ready--;
				x->state = F_WAITS;
				if (in->part && in->part->cls != in->cls && !in->dead && !in->gone) { /* only a parent's part of it is there */
					x->state = F_READY;
					in->ready++;
					later = 1;
				}
			} else if (__atomic_load_n(&in->owner, __ATOMIC_RELAXED) == (void *)me()) {
				if (x->state != F_READY) in->ready++;
				x->state = F_READY;
			} else theirs = 1;
		}
		unlock();
		if (later) { release(in); return 1; }
		if (mine) break;
		if (!theirs) return in != 0; /* goes on later; if the object is gone, fibers_end has queued it */
		if (turn < 200) continue;
		if (!start) start = now_ms();
		else if (now_ms() - start > 10000) {
			lock();
			wake_later(x);
			unlock();
			return 1;
		}
		nap();
	}
	if (in->dead || in->gone) { fiber_cancel(x); release(in); return 1; }
	umethod *m = x->m;
	thread *t = here();
	u32 pins = in->pins;
	frame f;
	ZERO(&f, sizeof f);
	f.inst = in;
	f.part = in->part;
	frame_push(t, &f);
	give_things(t, x);
	return leave(in, m, &f, pins, fiber_run(t, x), fiber_trap);
}

/* The object is free: the first one that is ready goes on, on the main thread. */
static int fiber_next(inst *in) {
	fiber *first = 0;
	int on_main = me() == main_thread;
	lock();
	for (fiber *x = in->fibers; x; x = x->next) {
		if (x->state != F_READY) continue;
		if (on_main) first = x; /* the oldest */
		else { x->state = F_WAITS; wake_later(x); }
	}
	if (!first) in->ready = 0;
	unlock();
	return first ? fiber_resume(first) : 1;
}

static void fiber_wake(fiber *x) {
	if (x->state == F_RUNS) x->came = 1;
	else fiber_resume(x);
}

static void on_signal(void *data, const GDExtensionConstVariantPtr *args, GDExtensionInt n, GDExtensionVariantPtr ret, GDExtensionCallError *e) {
	(void)ret;
	ticket *k = data;
	int on_main = me() == main_thread;
	value *copy = n > 0 ? allocate(sizeof(value) * (u64)n) : 0;
	for (GDExtensionInt i = 0; i < n; i++) variant_new_copy(&copy[i], args[i]);
	e->error = GDEXTENSION_CALL_OK;
	lock();
	fiber *x = k->armed ? k->x : 0;
	if (x) {
		k->armed = 0;
		if (!k->stays) { k->x = 0; x->ticket = 0; }
		x->args = copy;
		x->nargs = (u32)n;
		if (!on_main) wake_later(x);
	}
	unlock();
	if (!x) {
		for (GDExtensionInt i = 0; i < n; i++) variant_destroy(&copy[i]);
		if (copy) mem_free2(copy, 0);
	} else if (on_main) fiber_wake(x);
}

/* The last Callable is gone. If the signal has not come, it never will: its object was freed. */
static void on_ticket_gone(void *data) {
	ticket *k = data;
	int on_main = me() == main_thread, end = 0;
	lock();
	int last = !--k->refs;
	fiber *x = last ? k->x : 0;
	if (x) {
		x->ticket = 0;
		if (k->armed) x->begun = 0; /* if it was just about to wait, it ends there */
		end = k->armed && x->state == F_WAITS;
		if (end && !on_main) { x->cancel = 1; wake_later(x); }
	}
	unlock();
	if (last) mem_free2(k, 0);
	if (end && on_main) fiber_cancel(x);
}

/* In every frame, on the main thread: what other threads have left to do. */
static void on_frame(void) {
	u32 count = 0;
	if (!__atomic_load_n(&woken, __ATOMIC_RELAXED)) return;
	lock();
	for (fiber *x = woken; x; x = x->woken) count++;
	unlock();
	while (count--) {
		lock();
		fiber *x = woken;
		int end = 0;
		if (x) { unqueue(x); end = x->cancel || !x->in; }
		unlock();
		if (!x) return;
		if (end) fiber_cancel(x);
		else fiber_wake(x);
	}
}

/* The object is about to go. */
static void fibers_end(inst *in) {
	if (me() == main_thread) {
		while (in->fibers) fiber_cancel(in->fibers);
		return;
	}
	lock();
	while (in->fibers) {
		fiber *x = in->fibers;
		in->fibers = x->next;
		x->in = 0; /* its state stays: the main thread may just be ending it */
		if (x->ticket) x->ticket->armed = 0; /* its signal may still come before the next frame */
		wake_later(x);
	}
	unlock();
}

/* ---- What the generated code calls, on the method's own stack ---- */

/* First of all, before bgd_init. */
void bgd_await_setup(u64 get_proc, u64 lib) {
	const loop_callbacks all = { 0, 0, on_frame };
	*(void **)&set_loop_callbacks = ((void *(*)(const char *))get_proc)("register_main_loop_callbacks");
	if (set_loop_callbacks) set_loop_callbacks((void *)lib, &all);
}

/* The references that the running method has got since `mark` are released again. */
u32 bgd_await_mark(void) { return here()->nrefs; }
void bgd_await_forget(u32 mark) {
	thread *t = here();
	in_clear(t);
	while (t->frame && t->nrefs > t->frame->refs && t->nrefs > mark) ref_drop(t->refs[--t->nrefs]);
}

/* The method takes or gives back the fields of `cls`. Returns the class of the object, which may extend it. */
u32 bgd_await_whole(u32 cls) {
	fiber *x = me()->fiber;
	if (!x) return ~(u32)0;
	x->held = cls;
	return x->in->cls->index;
}

/* The next bgd_await_stop waits for this signal. After an error, it ends the method instead. Returns 0 if the method
 * cannot even give the object back. */
_Bool bgd_await_begin(u32 cls, u64 source, const char *signal, size_t n) {
	fiber *x = here()->fiber;
	if (!x) return 0;
	if (x->held != cls) {
		fail2(x->m->owner->name, x->m->name, "a method can wait only with its own object as a whole: call `wait_for` and the like on `this`, not on `this.base`");
		return 0;
	}
	x->begun = x->came = 0;
	args_clear(x);
	if (x->in->gone) return 1; /* the method freed its own object: nothing is left to go on for */
	int again = source && source == x->source && n && n == x->ntext && !__builtin_memcmp(x->text, signal, n);
	void *object = source ? object_of(source) : 0;
	if (again && object && x->probes) { /* the connection of the last wait may still be there; somebody may have cut it */
		u8 yes = 0;
		lock();
		ticket *k = x->ticket;
		if (k) k->armed = x->begun = 1;
		unlock();
		if (k) {
			/* This runs nobody's code and needs little room, so it may run on the method's own stack. */
			const void *a[2] = { &x->signal, &x->probe };
			direct.ptrcall(object_is_connected, object, a, &yes);
			if (yes) return 1;
			lock();
			if (x->ticket == k && k->armed) k->armed = x->begun = 0;
			yes = x->begun; /* another thread was faster, and the signal is here */
			unlock();
			if (yes) return 1;
		}
	}
	detach(x);
	if (!again) signal_clear(x);
	if (!object) {
		fail2(x->m->owner->name, x->m->name, source ? "waits for a signal of an object that has been freed; the method ends here" : "waits for a signal of a null object; the method ends here");
		return 1;
	}
	ticket *k = allocate(sizeof *k);
	value c;
	i64 once = again ? 0 : 4, error = 1;
	k->refs = 1;
	k->stays = (u8)again;
	if (!again) {
		new_name(&x->signal, signal, n);
		x->source = source;
		x->ntext = n <= sizeof x->text ? (u32)n : 0;
		COPY(x->text, signal, x->ntext);
	}
	new_callable(&c, k, x->object, on_signal, on_ticket_gone);
	if (again) { new_callable(&x->probe, k, x->object, on_signal, 0); x->probes = 1; } /* does not count */
	/* Another thread may emit the signal as soon as it is connected. */
	lock();
	k->x = x;
	k->armed = 1;
	x->ticket = k;
	x->begun = 1;
	unlock();
	const void *a[3] = { &x->signal, &c, &once };
	object_method_bind_ptrcall(object_connect, object, a, &error);
	if (error) {
		lock();
		k->x = 0;
		k->armed = 0;
		x->ticket = 0;
		x->begun = 0;
		unlock();
		fail2(x->m->owner->name, x->m->name, "waits for a signal that the object does not have; the method ends here");
	}
	destroy_of[K_CALLABLE](&c);
	return 1;
}

/* Waits. False if the method has to end. The object's fields are back in their box. */
_Bool bgd_await_stop(void) {
	thread *t = here();
	fiber *x = t->fiber;
	if (!x || !t->frame) return 0;
	in_clear(t);
	pop_to(t, t->frame->top);
	lock();
	int came = x->came, begun = x->begun;
	x->begun = 0;
	if (!came && begun) x->state = F_WAITS;
	unlock();
	if (came) return 1;
	if (!begun) { x->cancel = 1; return 0; }
	keep_things(t, t->frame, x);
	SwitchToFiber(x->back);
	return !x->cancel;
}

u32 bgd_await_count(void) { fiber *x = here()->fiber; return x ? x->nargs : 0; }

void bgd_await_value(u32 i) {
	thread *t = here();
	fiber *x = t->fiber;
	in_clear(t);
	if (x && i < x->nargs) in_view(t, K_VARIANT, &x->args[i]);
}
#endif
