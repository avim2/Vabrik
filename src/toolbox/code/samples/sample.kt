package com.example

import kotlin.math.max as biggest

typealias Names = Map<String, List<Int>> // @@ typealias Names +0
const val LIMIT = 10 // @@ val LIMIT +0
private val table = mapOf("fun fake() {" to 1) // @@ val table +0
val String.last: Char // @@ val last +1
    get() = this[length - 1]

fun add(a: Int, b: Int): Int = a + b // @@ fun add +0
fun <T : Comparable<T>> List<T>.largest(): T? { // @@ fun List::largest +2
    return this.maxOrNull()
}
suspend inline fun <reified T> fetch(url: String, crossinline done: (T) -> Unit) { // @@ fun fetch +4
    val text = "class Fake { ${url.length} } $url"
    val raw = """fun no() { ${if (url == "}") 1 else 2} """
    fun inner() { } // @@ fun inner +0
}
@Serializable
data class Person(val name: String, var age: Int = 3) : Base(name), Named { // @@ class Person +18
    val title: String by lazy { "x" } // @@ val title +0
    var level = 0 // @@ var level +5
        private set
        get() = field + 1
        set(value) {
            field = value
        }
    constructor(name: String) : this(name, 1) { println("}") } // @@ constructor constructor +0
    init { println(name) }
    override fun toString() = "Person($name)" // @@ fun toString +0
    abstract fun area(): Double // @@ fun area +0
    companion object { // @@ object Companion +2
        fun of(s: String) = Person(s) // @@ fun of +0
    }
    inner class Part { operator fun plus(o: Part): Part = o } // @@ class Part +0 | fun plus +0
    enum class Color(val rgb: Int) { RED(1), GREEN(2); fun hex() = "$rgb" } // @@ class Color +0 | fun hex +0
    fun `a name with spaces`() { } // @@ fun a name with spaces +0
}
sealed interface Shape { // @@ interface Shape +3
    object Empty : Shape // @@ object Empty +0
    data class Circle(val r: Double) : Shape // @@ class Circle +0
}
fun interface Action { fun act(x: Int) } // @@ interface Action +0 | fun act +0
object Registry { val all = mutableListOf<Shape>() } // @@ object Registry +0 | val all +0
class Empty // @@ class Empty +0
class WithPrivate private constructor(val a: Int) // @@ class WithPrivate +0
fun main() { // @@ fun main +3
    val o = object : Action { override fun act(x: Int) { } } // @@ fun act +0
    listOf(1).forEach { it -> println(it) }
}
