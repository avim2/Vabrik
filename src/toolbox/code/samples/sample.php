<html><body>function fake() { }
<?php
declare(strict_types=1);
namespace App\Http; // @@ namespace App\Http +0

use App\Models\{User, Post as Entry};
use function App\helper;

const VERSION = '1.0', BUILD = 3; // @@ const VERSION +0 | const BUILD +0
define('ROOT_DIR', __DIR__); // @@ const ROOT_DIR +0

# class Fake { }
#[Attribute(Attribute::TARGET_CLASS)]
abstract class Controller extends Base implements A, B // @@ class Controller +23
{
    use Loggable, Other { log as protected; }
    public const LIMIT = 10; // @@ const LIMIT +0
    private ?string $name = "class {";
    public function __construct(private readonly User $user, protected int $n = 3) {} // @@ method __construct +0
    public static function &make(array $a = [], ?Closure $f = null): static // @@ method make +8
    {
        $x = function ($y) use ($a) { return $y; };
        $o = new class extends Base { public function inner() { } }; // @@ method inner +0
        $s = <<<EOT
        function nope() { {$a['x']}
        EOT;
        return new static();
    }
    abstract protected function draw(): void; // @@ method draw +0
    final public function list(): array { return ['a' => "$this->name {$this->name}"]; } // @@ method list +0
    public function text() // @@ method text +5
    {
        // } ?> still in the class
        <?php
        return Controller::class;
    }
}
interface Shape { const SIDES = 3; public function area(): float; } // @@ interface Shape +0 | const SIDES +0 | method area +0
trait Loggable { private function log($m) { echo $m; } } // @@ trait Loggable +0 | method log +0
enum Suit: string { case Hearts = 'H'; public function label(): string { return 'x'; } } // @@ enum Suit +0 | method label +0
function helper(int ...$n): int { return array_sum($n); } // @@ function helper +0
if (!function_exists('late')) {
    function late() { } // @@ function late +0
}
$f = fn($x) => $x * 2;
?>
<p>class NotCode { }</p>
<?php function last_one() { return 1; } // @@ function last_one +0
