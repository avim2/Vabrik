# Guide

All code of a project that Godot should see is in one `namespace`, in as many `.blood` files and folders as you like.
Godot's names are written into the same namespace, so `Node2D` or `Input` need no prefix.

## Classes

A struct whose first field is `base: SomeGodotClass` is a class for Godot. Every other field needs a default value.

```blood
/// @icon("res://enemy.svg")
/// @signal hit(amount: i64)
/// @signal died
pub struct Enemy {
    base: CharacterBody2D
    /// @export
    hp: i64 = 100
    speed: f64 = 80.0
}

pub fn Enemy._ready(mut this: Enemy) needs { Godot } {
    this.base.add_to_group("enemies")
}

pub fn Enemy.damage(mut this: Enemy, amount: i64, critical: bool = false) needs { Godot } {
    this.hp -= if critical { amount * 2 } else { amount }
    this.emit_hit(amount)
    if this.hp <= 0 {
        this.emit_died()
        this.base.queue_free()
    }
}
```

- `this.base` is the Godot object. It has every method of its class and of the classes that one extends.
- Functions that talk to the engine say `needs { Godot }`. `Player._process` and the like are Godot's own callbacks;
  the build tells you the right form if you write one differently.
- Every `pub fn` whose types Godot knows can be called from GDScript, signals and the editor. A function without `this`
  is static. Use `priv fn` for what should stay inside. `bgd gen` lists what Godot cannot see and why.
- `/// @tool` runs a class in the editor too. `/// @abstract` keeps it out of the *Create New Node* dialog.
- Your own enums work in properties, signals and methods. Give them `@derive(Copy, Eq)`, so that they are passed on
  like numbers.

Godot has one list of names for a class and everything it extends. The build says so if an exported field or a signal has
a name that is taken, and warns if a method has one: Godot would go on calling its own `get_name`, not yours.

A class can extend another Blood class. A method with the same name, parameters and result replaces the parent's one, also
for code that knows the object only as its parent (`Enemy.Ref`). Call the parent's one yourself if you want it too.
Inside the parent, `Enemy.damage(mut this, 5)` is always the parent's own.

```blood
pub struct Boss { base: Enemy, phase: i64 = 1 }

pub fn Boss._ready(mut this: Boss) needs { Godot } {
    Enemy._ready(mut this.base)
    this.base.hp = 500
}
```

## Properties

Write the annotation in a `///` comment above the field.

| | |
|---|---|
| `@export` | show in the inspector and save |
| `@export_range(0, 100, 5, "or_greater")` | a slider |
| `@export_enum("Sword", "Bow")`, `@export_flags("Fire", "Ice")` | choices for a number; an enum of your own needs only `@export` |
| `@export_file("*.txt")`, `@export_dir`, `@export_global_file`, `@export_global_dir` | paths |
| `@export_multiline`, `@export_placeholder("Name")` | texts |
| `@export_node_path("Button")` | a path to a node |
| `@export_array(PackedScene)` | the type in an `Array` |
| `@export_color_no_alpha`, `@export_exp_easing` | |
| `@export_flags_2d_physics` and `_2d_render`, `_2d_navigation`, the same with `3d`, `@export_flags_avoidance` | layers |
| `@export_group("Fight")`, `@export_subgroup("Magic")` | a heading above this field |
| `@export_storage` | save, but do not show |
| `@property` | for scripts only: not shown, not saved |
| `@export_custom(PropertyHint.LINK, "suffix:m")` | any other hint of Godot |

Godot reads and writes them with `get_hp` and `set_hp`. Write `pub fn Enemy.set_hp(mut this: Enemy, value: i64)`
yourself to check a value or to react to it.

## Signals

`/// @signal hit(amount: i64)` above the class makes `this.emit_hit(5)`. Every signal of Godot and of your classes has
a `connect_` function, which takes an object and the name of its method:

```blood
pub struct Door { base: Area2D, open: bool = false }

pub fn Door._ready(this: Door) needs { Godot } {
    this.base.connect_body_entered(this.base, "on_body_entered")
}

pub fn Door.on_body_entered(mut this: Door, body: Node2D) needs { Godot } {
    if body.is_in_group("enemies") { return }
    this.open = true
    GD.print("Welcome, ${body.get_name()}")
}
```

## Nodes and objects

```blood
pub struct Spawner { base: Node2D, made: i64 = 0 }

pub fn Spawner.spawn(mut this: Spawner) needs { Godot } {
    // Godot's own classes
    let label = Label.at(this.base, "UI/Count")
    let sound = AudioStreamPlayer.new()
    this.base.add_child(sound)
    // Your classes are named with .Ref when you hold one from outside
    let enemy = Enemy.Ref.new()
    enemy.set_hp(50)
    enemy.connect_died(this.base, "on_enemy_died")
    enemy.base().set_position(Vector2.new(100.0, 20.0))
    this.base.add_child(enemy)
    this.made += 1
    label.set_text("${this.made} made")
    // From a scene
    let scene = PackedScene.load("res://enemy.tscn")
    if Enemy.Ref.cast(scene.instantiate()) is .Some(other) {
        other.damage(10)
        this.base.add_child(other)
    }
}

pub fn Spawner.on_enemy_died(this: Spawner) needs { Godot } { GD.print("one less") }
```

- `X.at(node, path)` gets a child, `X.load(path)` a resource, `X.new()` makes one, `X.cast(object)` gives an `Option`,
  `X.of(object)` treats an object as one of the classes it extends, and `X.list(array)` picks the ones of a class.
- An object is a small value that you can copy and keep. If the object has been freed, `exists()` is false, and calling
  it prints an error and gives a zero or empty value. Nothing crashes.
- `free()` and `queue_free()` work as in GDScript. Resources and other counted objects free themselves.
- Singletons have no object: `Input.is_action_pressed("jump")`, `OS.get_name()`. Pass one along with `Input.singleton()`.
- Names that Blood already uses get a prefix: Godot's `Mutex` is `GodotMutex`. If you define a `Timer` yourself,
  Godot's is `GodotTimer`.

## Values

Whole numbers are `i64`, others `f64`, texts `str`, packed arrays `Vec<...>`. `Vector2`, `Color`, `Transform3D` and the
like are plain structs. Blood has no operators for them, so write `a.add(b)`, `a.sub(b)`, `a.mulf(2.0)`, `a.neg()`.

```blood
pub fn values() needs { Godot } {
    let list = Array.of([1i64.to_variant(), "two".to_variant()])
    list.push_back(Vector2.ONE)
    let table = Dictionary.new()
    let _ = table.set("list", list)
    match table.get("list") {
        .Array(a) => GD.print(a.size())
        _ => GD.push_error("no list")
    }
    let n = list.get(0).as_i64() ?? 0
    GD.print("first: $n, wave: ${GD.sin(1.5)}")
}
```

`Variant` is an enum that you can `match`; `as_i64()`, `as_str()`, `as_object()` and the like give an `Option`.

An `Array`, `Dictionary`, `Callable` or `Signal` that you got lives until the callback that is running returns, and
so does a counted object. Put it in a field of your class to keep it: in an `Option`, `Result`, `Vec`, `Map`, `Set`,
`Box`, array, tuple, or a struct or enum of your own, however deep. The build refuses a field whose content the bindings
cannot see, such as `Shared<Resource>`. Collections that only Blood uses are better a `Vec` or `Map`.

## Waiting

A method that says `needs { Godot, Await }` can wait. The game goes on meanwhile, and so can others who use this object:

```blood
/// @signal exploded
pub struct Bomb { base: Node2D, fuse: f64 = 2.0 }

pub fn Bomb._ready(mut this: Bomb) needs { Godot, Await } {
    for left in 0..3 {
        GD.print("${3 - left} ...")
        this.wait_seconds(this.fuse / 3.0)
    }
    let tween = this.base.create_tween()
    let _ = tween.tween_property(this.base, "scale", Vector2.new(4.0, 4.0), 0.3)
    this.wait_for(tween, "finished")
    this.emit_exploded()
    this.base.queue_free()
}
```

| | waits |
|---|---|
| `this.wait_for(object, "signal")` | for a signal, and gives what comes with it as a `Vec<Variant>` |
| `this.wait_seconds(2.0)` | like `get_tree().create_timer(2.0)` in GDScript, also while the game is paused |
| `this.wait_frame()`, `this.wait_physics_frame()` | for the next frame, right before `_process` or `_physics_process` |

- Whoever calls such a method goes on at its first wait. So it has no result; it can emit a signal at its end, and others can
  wait for that.
- After a wait, the fields of `this` may have changed, and an object may have been freed: `x.exists()` tells. Variables of the
  method keep what they had, and Arrays and other things of Godot in them stay alive.
- If the object itself is freed, or the one it waits for, the method ends at that wait. What its variables hold in Blood's own
  memory (a `Vec`, a `str`) is lost then until the game ends, so do not do this thousands of times with large ones.
- As long as the method waits for a counted object that it got itself, such as a `Tween`, that object stays alive. If somebody kills the Tween, its
  signal never comes, and the method waits until its own object is freed.
- What a method gets from Godot in a loop (an `Array`, a counted object) stays until the method ends. A loop that runs for the
  whole game should therefore only wait and count, and start the rest with `this.base.call_deferred("work", [])`. Timers of
  `wait_seconds` do not collect.
- A function that you call from such a method can wait too, if it says `needs { Await }` and gets `mut this`.
- `this.base.some_method()` of a parent class in Blood cannot wait when you call it from a method of the child. Methods that
  the child inherits or replaces can.
- The rest of a waiting method always runs on the main thread, also if another thread emits the signal.
- Each method that waits takes about 26 KB of memory, and to go on and wait again about 0.3 microseconds. For
  thousands of things that move in every frame, one `_process` is still better.
- This works on Windows only so far. Elsewhere the build stops with a message, and you connect a signal to a second method:
  `timer.connect_timeout(this.base, "explode")`.

## Calls that come back

Blood lets only one method at a time use an object's fields. While one of your methods runs and it is called on the same object
again, a call without a result waits and runs by the next frame, and one that must give a result prints an error.

Signals are no problem: `emit_hit` hands the fields back for as long as the signal runs. Do the same around another call
that may come back to your object:

```blood
pub fn Boss.ask(mut this: Boss, other: Object) -> i64 needs { Godot } {
    let me = this.handle()
    this.unlocked { => other.call("judge", [me.to_variant()]) }.as_i64() ?? 0
}
```

One case is left: while a method that a class *inherits* from a Blood parent emits a signal, handlers can use what the
parent has. The fields and methods of the child, also those that replace a parent's one, have to wait as above.

## Threads

Godot's `WorkerThreadPool` runs a method of one of your objects on another thread, while the game goes on:

```blood
pub struct Sums {
    base: RefCounted
    /// @property
    total: i64 = 0
}

pub fn Sums.add_up(mut this: Sums, to: i64) { for i in 0..to { this.total += i } }

pub struct Office { base: Node, sums: Option<Sums.Ref> = .None, task: i64 = -1 }

pub fn Office._ready(mut this: Office) needs { Godot } {
    let sums = Sums.Ref.new()
    this.task = WorkerThreadPool.add_task(Callable.new(sums, "add_up").bind([1000000i64.to_variant()]))
    this.sums = .Some(sums)
}

pub fn Office._process(mut this: Office, delta: f64) needs { Godot } {
    if this.task < 0 || !WorkerThreadPool.is_task_completed(this.task) { return }
    let _ = WorkerThreadPool.wait_for_task_completion(this.task)
    this.task = -1
    if this.sums is .Some(sums) { GD.print("the sum is ${sums.get_total()}") }
}
```

Give the work to an object of its own, as here, and let its `base` be `RefCounted`: a node must not send signals from another
thread. Wait for tasks that still run in `_exit_tree`. [red_tide](../examples/red_tide) moves its sea this way.

A call from another thread waits until the method that is running on that object is done, so every object is safe to share.
A method that itself waits for a thread which uses this object has to do that inside `this.unlocked { => ... }`;
otherwise the two wait for each other, until the runtime gives up after 10 seconds and prints an error.

## Multiplayer

```blood
/// @signal said(text: str)
pub struct Chat { base: Node }

/// @rpc(any_peer, call_local, reliable)
pub fn Chat.say(mut this: Chat, text: str) needs { Godot } { this.emit_said(text) }

pub fn Chat.send(this: Chat, text: str) needs { Godot } { let _ = this.base.rpc("say", [text.to_variant()]) }
```

`@rpc` takes `any_peer` or `authority`, `call_local` or `call_remote`, `reliable`, `unreliable` or `unreliable_ordered`,
and a channel number, as in GDScript.

## Mistakes

- A method may declare `fails { E }`. If it fails when Godot calls it, the failure is printed and the caller gets an empty value.
  `@derive(Show)` on `E` prints what is in it.
- A trap prints an error with the file and line. The game goes on without that object's code.
- Written by habit from Rust, these three do not build: `let mut x` (a `let` can be changed as it is), a variable called `move`
  (a word of the language), and keeping a parameter that is only read, as in `this.points = points`: write `points.clone()`, or
  `move points: ...` in the function's head.
- `GD.push_error` and `GD.push_warning` show up in Godot's debugger.
- Files, the clock and the other services in `std.sys` work as usual: `needs { std.sys.Fs }`. `std.tasks` does not work in
  methods that Godot calls; see [Threads](#threads).

## Fast loops

A loop over numbers becomes several times faster if the compiler can use the processor's vector units, which work on eight
`f32` at once. It can if the numbers are in plain arrays, a small function gets *slices* of them, and the function starts by
comparing their lengths, so that the loop needs no checks:

```blood
pub struct Water { base: Node3D, size: u64 = 256, height: Vec<f32> = [], speed: Vec<f32> = [] }

pub fn Water._ready(mut this: Water) {
    this.height = Vec.filled(this.size * this.size, 0.0)
    this.speed = Vec.filled(this.size * this.size, 0.0)
}

pub fn Water._physics_process(mut this: Water, delta: f64) {
    let n = this.size
    for y in 1..n - 1 {
        let at = y * n
        flow(this.height[at - n..at], this.height[at..at + n], this.height[at + n..at + n + n],
            mut this.speed.slice_mut(at, at + n))
    }
}

fn flow(above: [f32], row: [f32], below: [f32], mut speed: [f32]) {
    let n = row.len()
    if above.len() != n || below.len() != n || speed.len() != n { return }
    for x in 1..n - 1 {
        speed[x] += (row[x - 1] + row[x + 1] + above[x] + below[x] - row[x] * 4.0) * 0.2
    }
}
```

An `if` with a sum in it, or a step that needs the result of the one before, keeps a loop from this. Give Godot the result in
one call (`MultiMesh.set_buffer`, `Image.set_data`) instead of one call per item.

Builds use what processors have since about 2013 (x86-64-v3 with AVX2). For older ones, set the variable
`BLOOD_CPU=x86-64` when you build.

## Exporting a game

Export as usual with Godot; it takes `bin/<name>.dll` along. Run `bgd build` first. Your source files are not packed.

## Settings

`bgd.json` next to `project.godot` is optional:

```json
{ "api": "used", "godot": "C:/Godot/Godot.exe", "blood": "C:/blood/bin/blood.exe" }
```

`"api": "used"` writes only the Godot functions whose names are in your code, instead of everything of the classes
that you mention, so the generated files are smaller. The variables `GODOT` and `BLOOD` name the
programs too.
