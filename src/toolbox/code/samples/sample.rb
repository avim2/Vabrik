# class Fake; end
require 'set'
module App # @@ module App +68
  VERSION = '1.0' # @@ const VERSION +0
  Point = Struct.new(:x, :y) do # @@ const Point +2
    def length; Math.sqrt(x * x + y * y); end # @@ def length +0
  end
  class Error < StandardError; end # @@ class Error +0
  class Core::User < Base # @@ class Core::User +59
    attr_accessor :name, :age # @@ attribute name +0 | attribute age +0
    attr_reader :id # @@ attribute id +0
    LIMITS = { # @@ const LIMITS +3
      low: 1,
      end: 5,
    }.freeze
    def initialize(name, age = 3) # @@ def initialize +4
      @name = name
      @age = age if age > 1
      @x = if age then 1 else 2 end
    end
    def self.create(**opts) # @@ def self::create +5
      opts.each do |k, v|
        next unless v
        puts "end #{k} def fake"
      end
    end
    def valid?; true; end # @@ def valid? +0
    def name=(value) # @@ def name= +2
      @name = value
    end
    def ==(other) = name == other.name # @@ def == +0
    def [](i) # @@ def [] +2
      i
    end
    def twice(n) = n * 2 # @@ def twice +0
    def loops # @@ def loops +15
      while true do
        break
      end
      until false
        x = 1
      end
      for i in 1..3 do
        puts i
      end
      x += 1 while x < 5
      begin
        x
      end until x > 3
      x
    end
    def pick(v) # @@ def pick +8
      case v
      when 1 then :end
      when 2 then v.class
      else
        v / 2 / 3
      end
      %w[def end class].each { |w| w }
    end
    class << self
      def build; new; end # @@ def build +0
    end
    define_method(:dynamic) { 1 } # @@ def dynamic +0
    private def secret(a, b) # @@ def secret +2
      a =~ /end def #{b}/
    end
  end
  def self.setup # @@ def self::setup +1
  end if false
end
=begin
class InComment
end
=end
def text # @@ def text +5
  <<~SQL
    def fake
    end
  SQL
end
__END__
class After
end
