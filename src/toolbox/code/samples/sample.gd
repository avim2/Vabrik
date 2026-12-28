@tool
class_name Player extends CharacterBody2D # @@ class_name Player +0
# func fake():
signal died(by) # @@ signal died +0
enum State { IDLE, RUN } # @@ enum State +0
const SPEED := 300.0 # @@ const SPEED +0
@export var health: int = 100 # @@ var health +0
@export_range(0, 10) var armor = 3 # @@ var armor +0
@onready var sprite = $Sprite2D # @@ var sprite +0
var level := 1: # @@ var level +2
	set(value):
		level = value
static func make() -> Player: # @@ func make +1
	return Player.new()
func _physics_process(delta): # @@ func _physics_process +5
	var local = 1
	if Input.is_action_pressed("func fake():"):
		velocity.x = SPEED

	move_and_slide()
class Item: # @@ class Item +3
	var count = 0 # @@ var count +0
	func use(): # @@ func use +1
		count -= 1
func last(): pass # @@ func last +0
