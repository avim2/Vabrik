# From C# to Blood

| C# | Blood |
|---|---|
| `public partial class Player : Node2D` | `pub struct Player { base: Node2D }` |
| `[Export] public int Hp = 10;` | `/// @export` above `hp: i64 = 10` |
| `[Export(PropertyHint.Range, "0,100")]` | `/// @export_range(0, 100)` |
| `[Signal] delegate void HitEventHandler(int n);` | `/// @signal hit(n: i64)` above the struct |
| `EmitSignal(SignalName.Hit, 5)` | `this.emit_hit(5)` |
| `timer.Timeout += OnTimeout` | `timer.connect_timeout(this.base, "on_timeout")` |
| `public override void _Ready()` | `pub fn Player._ready(mut this: Player) needs { Godot }` |
| `Position += v` | `this.base.set_position(this.base.get_position().add(v))` |
| `GetNode<Label>("UI/Score")` | `Label.at(this.base, "UI/Score")` |
| `GD.Load<Texture2D>("res://a.png")` | `Texture2D.load("res://a.png")` |
| `node as Player` | `Player.Ref.cast(node)` gives `Option<Player.Ref>` |
| `player.Hp` from another class | `player.get_hp()`, `player.set_hp(5)` on a `Player.Ref` |
| `new Timer()` | `Timer.new()` |
| `IsInstanceValid(x)` | `x.exists()` |
| `GD.Print($"hp {hp}")` | `GD.print("hp ${hp}")` |
| `[Tool]`, `[Rpc]`, `[Icon("...")]` | `/// @tool`, `/// @rpc`, `/// @icon("...")` |
| `Input.IsActionPressed("jump")` | `Input.is_action_pressed("jump")` |
| `Node.ProcessModeEnum.Always` | `Node.ProcessMode.ALWAYS` |
| `new Vector2(1, 2) * 3` | `Vector2.new(1.0, 2.0).mulf(3.0)` |
| `await ToSignal(timer, "timeout")` | `this.wait_for(timer, "timeout")` in a method with `needs { Godot, Await }` |
| `await Task.Delay(500)` | `this.wait_seconds(0.5)` |
| `async void Explode()` | `pub fn Bomb.explode(mut this: Bomb) needs { Godot, Await }` |
| `async Task<int>` | no result; emit a signal at the end |
| `Godot.Collections.Array` | `Array` |
| `List<T>`, `Dictionary<K, V>` | `Vec<T>`, `Map<K, V>` |

Names are the ones of GDScript, so Godot's own documentation fits. `bgd doc NAME` shows the exact form.
