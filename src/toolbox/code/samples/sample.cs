using System;
using static System.Math;
using Alias = System.Collections.Generic.List<int>;
[assembly: Something("class Fake { }")]
namespace App.Core; // @@ namespace App.Core +54

[Serializable]
public abstract partial class Repo<T> : Base<T>, IRepo where T : class, new() // @@ class Repo +35
{
    private readonly int _count = 3;
    public const string Name = "a{b"; // @@ const Name +0
    private static readonly Dictionary<string, int> Map = new() { ["a"] = 1 }; // @@ const Map +0
    public int Count { get; private set; } = 5; // @@ property Count +0
    public string Title => $"{Name}: {Count:N0} }}"; // @@ property Title +0
    public string Path => @"C:\"; // @@ property Path +0
    public T this[int i] { get => _items[i]; set { _items[i] = value; } } // @@ property this +0
    public event EventHandler Changed;
    static Repo() { } // @@ constructor Repo +0
    protected Repo(int count) : base(count) // @@ constructor Repo +3
    {
        _count = count;
    }
    ~Repo() { } // @@ method ~Repo +0
    [HttpGet("{id}")]
    public async Task<List<T>> GetAsync<TKey>(TKey id, CancellationToken ct = default) where TKey : struct // @@ method GetAsync +7
    {
        if (id is null) { return default; }
        void Local() { }
        var raw = """
            public class NotReal { }
            """;
    }
    public int Add(int a, int b) => a + b; // @@ method Add +0
    public abstract void Draw(); // @@ method Draw +0
    void IDisposable.Dispose() { } // @@ method IDisposable::Dispose +0
    public static Repo<T> operator +(Repo<T> a, Repo<T> b) => a; // @@ method operator + +0
    public static implicit operator int(Repo<T> r) => r._count; // @@ method operator int +0
    private (int, string) Pair() { return (1, "}"); } // @@ method Pair +0
    enum Kind { A, B = 2 } // @@ enum Kind +0
    #region things
    class Nested { int X { get; set; } } // @@ class Nested +0 | property X +0
    #endregion
}
public interface IRepo { void Save(); int Size { get; } } // @@ interface IRepo +0 | method Save +0 | property Size +0
public record Person(string First, string Last); // @@ record Person +0
public record struct Point(int X, int Y) { public int Sum => X + Y; } // @@ record Point +0 | property Sum +0
public delegate void Handler(object sender, EventArgs e); // @@ delegate Handler +0
internal static class Extensions // @@ class Extensions +11
{
    public static bool IsEmpty(this string s) => s.Length == 0; // @@ method IsEmpty +0
    [DllImport("user32.dll")]
    static extern int MessageBox(IntPtr h, string t); // @@ method MessageBox +0
#if DEBUG
    static void Log(string s) { } // @@ method Log +0
#else
    static void Log(string s, int level) { } // @@ method Log +0
#endif
    static char Brace = '{';
}
