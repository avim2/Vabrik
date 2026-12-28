package com.example.app;

import java.util.*;
import static java.lang.Math.max;

/** class Fake { void no() {} } */
@Entity(name = "class Fake {")
@SuppressWarnings({"unchecked", "rawtypes"})
public final class Sample<T extends Comparable<T>> extends Base<T> implements Runnable, Serializable { // @@ class Sample +44
    public static final int MAX = 10; // @@ const MAX +0
    private static final Map<String, List<Integer>> TABLE = new HashMap<>(); // @@ const TABLE +0
    private int count = 0;
    static { System.out.println("static {"); }
    { count = 1; }

    public Sample(int count) throws IOException { // @@ constructor Sample +2
        this.count = count;
    }

    @Override
    public void run() { // @@ method run +8
        Runnable r = new Runnable() {
            @Override public void run() { }
        };
        for (int i = 0; i < 3; i++) { count++; }
        String s = """
            void fake() {
            """;
    }

    public <K, V extends List<K>> Map<K, V> group(List<V> in, int... rest) { // @@ method group +2
        return null;
    }
    private static int[] numbers(int[] in) { return in; } // @@ method numbers +0
    abstract int area(); // @@ method area +0
    native long time(); // @@ method time +0
    @GetMapping(value = "/a/{id}") ResponseEntity<?> get(@PathVariable("id") final String id) { return null; } // @@ method get +0

    enum Color implements Named { // @@ enum Color +5
        RED("r") { @Override String label() { return "{"; } }, GREEN("g");
        private final String code;
        Color(String code) { this.code = code; } // @@ constructor Color +0
        String label() { return code; } // @@ method label +0
    }
    interface Named { String label(); default int size() { return 1; } } // @@ interface Named +0 | method label +0 | method size +0
    record Point(int x, int y) { // @@ record Point +3
        Point { if (x < 0) throw new IllegalArgumentException(); }
        double length() { return Math.sqrt(x * x + y * y); } // @@ method length +0
    }
    @interface Marker { String value() default "x"; } // @@ interface Marker +0 | method value +0
    static class Holder<E> { E item; E get() { return item; } } // @@ class Holder +0 | method get +0
    char brace = '{';
}
class Second { int one() { return 1; } } // @@ class Second +0 | method one +0
