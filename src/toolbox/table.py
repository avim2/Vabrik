# What ask_table runs (table.rs): reads tables from files and answers one SELECT over them. The program is handed in through
# stdin and never lies on disk; it gets a job as JSON, gives one answer as JSON, and uses Python's own modules only.
#
# Right before anything else:
#   - a cell is a number or a date only where its column says so without doubt. What was read, and how, is told; what was not
#     understood is empty in the typed column and still there as written in <name>_text.
#   - codes keep their zeros (0012), long numbers all their digits.
#   - money is added in decimals, and what was left out of a sum is told.
#   - a name that does not exist is an error, never a text (SQLite would take "Nmae" for the text Nmae).
# Only reading: one SELECT, an authorizer that allows nothing else, files opened for reading only, limits on time and size.
# The files are hostile: every size is counted while reading, never believed.
import codecs
import csv
import datetime
import filecmp
import json
import math
import os
import re
import shutil
import sqlite3
import struct
import sys
import time
import zipfile
from bisect import bisect_left
from collections import Counter
from decimal import Decimal, ROUND_HALF_UP, localcontext
from functools import lru_cache
from itertools import islice
from urllib.parse import quote
from xml.parsers import expat

LINE_MOST = 4_000_000        # letters in one line of a text file
FIELD_MOST = 1_000_000       # letters in one cell
CELLS_MOST = 6_000_000       # cells of one file
COLS_MOST = 1_500            # columns of one table
UNPACKED_MOST = 700_000_000  # bytes unpacked from one Excel file
SHEETS_MOST = 60


class Told(Exception):
    """words for the model"""


END = [0.0]


def in_time():
    if time.monotonic() > END[0]:
        raise Told("This took too long and was stopped. The file is too large for this tool.")


# ---------------------------------------------------------------- one cell

NA = {"", "-", "--", "---", "\u2013", "\u2014", "n/a", "na", "n.a.", "n. a.", "k.a.", "k. a.", "null", "none", "nil", "nan", "#n/a", "#na", "?", "tbd", "unknown", "unbekannt", "missing"}
SPACES = {ord(c): " " for c in "\u00a0\u2007\u2009\u202f\u200a"}
SPACES[0x2212] = "-"
SIGNS = {"\u20ac": "EUR", "$": "$", "\u00a3": "GBP", "\u00a5": "\u00a5", "\u20b9": "INR", "\u20bd": "RUB", "\u20ba": "TRY", "\u20a9": "KRW", "\u20aa": "ILS", "\u20bf": "BTC"}
CODES = "EUR USD GBP CHF JPY CNY INR CAD AUD NZD SEK NOK DKK PLN CZK HUF RON BGN TRY RUB UAH BRL MXN ZAR KRW SGD HKD ILS AED SAR THB BTC ETH"
MEASURES = "kg g mg t lb lbs oz km m cm mm mi ft l ml h hrs min s sec ms days d GB MB KB TB GiB MiB KiB kB kWh Wh MWh W kW MW V A Hz kHz MHz GHz C F bar pcs Stk Stk. St. h."
_code = "|".join(CODES.split())
_unit = "|".join(re.escape(u) for u in sorted(MEASURES.split(), key=len, reverse=True))
_sign = "".join(re.escape(s) for s in SIGNS)
FRONT = re.compile(r"^([+-]?)\s*(US\$|A\$|C\$|[" + _sign + r"]|(?:" + _code + r")(?=[\s\d.,+-]))\s*")
BACK = re.compile(r"\s*(%|\u2030|[" + _sign + r"]|(?<=[\d\s.,-])(?:" + _code + r")|(?<=[\d\s])(?:\u00b0C|\u00b0F|\u00b5m|m\u00b2|m\u00b3|m2|m3|" + _unit + r"))$")
PLAIN = re.compile(r"-?(?:0|[1-9][0-9]{0,17})")
PLAIN_DEC = re.compile(r"-?(?:0|[1-9][0-9]*)\.[0-9]+")
DIGITS = re.compile(r"[0-9]+")
YEAR = re.compile(r"(?:19|20)[0-9]{2}")
GROUPS = re.compile(r"([0-9]{1,3}(?:([ '\u2019])[0-9]{3})(?:\2[0-9]{3})*)(?:([.,])([0-9]+))?")
C_FULL = re.compile(r"([0-9]{1,3}(?:\.[0-9]{3})+),([0-9]+)")
D_FULL = re.compile(r"([0-9]{1,3}(?:,[0-9]{3})+)\.([0-9]+)")
D_INDIA = re.compile(r"([0-9]{1,2}(?:,[0-9]{2})+,[0-9]{3})(?:\.([0-9]+))?")
C_MANY = re.compile(r"[0-9]{1,3}(?:\.[0-9]{3}){2,}")
D_MANY = re.compile(r"[0-9]{1,3}(?:,[0-9]{3}){2,}")
ONE_SEP = re.compile(r"([0-9]*)([.,])([0-9]+)")
SCI = re.compile(r"[0-9](?:\.[0-9]+)?[eE][+-][0-9]{1,2}")


def value(text):
    d = Decimal(text)
    return int(d) if "." not in text and "e" not in text.lower() else d


def number(raw):
    """what a text is as a number: (kind, style, value, other value, unit).
    kind: num, amb (one separator that can be either), code (zeros in front, or more digits than a number can hold), or None.
    style: D (a dot for decimals), C (a comma), "" (nothing says); for amb the separator itself"""
    s = raw.translate(SPACES).strip()
    if not s or len(s) > 60 or not any(c in "0123456789" for c in s):
        return None
    minus = False
    if s[0] == "(" and s[-1] == ")":
        s, minus = s[1:-1].strip(), True
        if s[:1] in ("+", "-", ""):
            return None
    unit = ""
    m = FRONT.match(s)
    if m:
        unit = SIGNS.get(m[2], m[2])
        s = m[1] + s[m.end():]
    m = BACK.search(s)
    if m:
        u = SIGNS.get(m[1], m[1])
        if unit and u != unit:
            return None
        unit = u
        s = s[:m.start()].rstrip()
    if s[-1:] == "-" and s[:1] not in ("+", "-") and not minus:
        s, minus = s[:-1].rstrip(), True
    # ("2019-" is since 2019, and "(2019)" the year something appeared)
    if minus and YEAR.fullmatch(s) and not unit:
        return None
    plus = False
    if s[:1] in ("+", "-"):
        if minus:
            return None
        plus, minus = s[0] == "+", s[0] == "-"
        s = s[1:].lstrip()
    if not s or s[0] not in "0123456789.,":
        return None
    code = ("code", "", None, None, unit)

    def give(style, text, other=None):
        whole = text.split(".")[0].lstrip("0")
        # (a whole number holds 18 digits, one with decimals 15 in all: beyond that it is kept as a text)
        if len(whole) > 18 or ("." in text and len(whole) > 12 and len(whole) + len(text.split(".")[1]) > 15):
            return code
        v = value(text)
        o = value(other) if other is not None else None
        if minus:
            v = -v
            o = -o if o is not None else None
        return ("amb" if other is not None else "num", style, v, o, unit)

    if DIGITS.fullmatch(s):
        # (a plus and many digits is a telephone number)
        if (len(s) > 1 and s[0] == "0") or (plus and len(s) > 7):
            return code
        return give("", s)
    m = GROUPS.fullmatch(s)
    if m:
        whole = re.sub(r"[^0-9]", "", m[1])
        if whole[0] == "0":
            return None
        return give({".": "D", ",": "C"}.get(m[3], ""), whole + ("." + m[4] if m[4] else ""))
    if s[0] != "0":
        m = C_FULL.fullmatch(s)
        if m:
            return give("C", m[1].replace(".", "") + "." + m[2])
        m = D_FULL.fullmatch(s) or D_INDIA.fullmatch(s)
        if m:
            return give("D", m[1].replace(",", "") + ("." + m[2] if m[2] else ""))
        if C_MANY.fullmatch(s):
            return give("C", s.replace(".", ""))
        if D_MANY.fullmatch(s):
            return give("D", s.replace(",", ""))
    m = ONE_SEP.fullmatch(s)
    if m:
        whole, sep, rest = m[1], m[2], m[3]
        if len(whole) > 1 and whole[0] == "0":
            return code
        dec = (whole or "0") + "." + rest
        if len(rest) == 3 and 1 <= len(whole) <= 3 and whole != "0":
            return give(sep, dec, whole + rest)
        return give("D" if sep == "." else "C", dec)
    if SCI.fullmatch(s):
        d = Decimal(s)
        return ("num", "D", -d if minus else d, None, unit)
    return None


MONTHS = {}
for _i, _names in enumerate(["january jan januar janvier enero", "february feb februar febrero", "march mar m\u00e4rz maerz mrz mars marzo", "april apr avril abril", "may mai mayo", "june jun juni juin junio", "july jul juli juillet julio", "august aug ao\u00fbt agosto", "september sep sept septembre", "october oct oktober okt octobre", "november nov novembre", "december dec dezember dez d\u00e9cembre"]):
    for _n in _names.split():
        MONTHS[_n] = _i + 1
TIME = r"(?:[ T,]+([0-9]{1,2}):([0-9]{2})(?::([0-9]{2})(?:[.,][0-9]+)?)?\s*([AaPp][Mm])?\s*(Z|[+-][0-9]{2}:?[0-9]{2})?)?"
YMD = re.compile(r"([0-9]{4})([-/.])([0-9]{1,2})\2([0-9]{1,2})" + TIME)
DOTS = re.compile(r"([0-9]{1,2})\.\s?([0-9]{1,2})\.\s?([0-9]{4}|[0-9]{2})" + TIME)
SLASH = re.compile(r"([0-9]{1,2})([/-])([0-9]{1,2})\2([0-9]{4}|[0-9]{2})" + TIME)
WORD1 = re.compile(r"([0-9]{1,2})(?:\.|st|nd|rd|th)?[ -]([^\W\d_]{3,9})\.?,?[ -]([0-9]{4}|[0-9]{2})" + TIME)
WORD2 = re.compile(r"([^\W\d_]{3,9})\.? ([0-9]{1,2})(?:st|nd|rd|th)?,? ([0-9]{4})" + TIME)
CLOCK = re.compile(r"([0-9]{1,4}):([0-5][0-9])(?::([0-5][0-9]))?")


def day(raw):
    """(order, year, month, day, time, two digits) of a date as written; order: ok, or ? where day and month can be either"""
    s = raw.translate(SPACES).strip()
    if not 6 <= len(s) <= 40 or not any(c in "0123456789" for c in s):
        return None
    order = "ok"
    m = YMD.fullmatch(s)
    if m:
        y, mo, d, t = m[1], m[3], m[4], m.groups()[4:]
    elif DOTS.fullmatch(s):
        m = DOTS.fullmatch(s)
        d, mo, y, t = m[1], m[2], m[3], m.groups()[3:]
    elif SLASH.fullmatch(s):
        m = SLASH.fullmatch(s)
        d, mo, y, t = m[1], m[3], m[4], m.groups()[4:]
        order = "?"
    else:
        m = WORD1.fullmatch(s)
        if m and m[2].lower() in MONTHS:
            d, mo, y, t = m[1], MONTHS[m[2].lower()], m[3], m.groups()[3:]
        else:
            m = WORD2.fullmatch(s)
            if not m or m[1].lower() not in MONTHS:
                return None
            d, mo, y, t = m[2], MONTHS[m[1].lower()], m[3], m.groups()[3:]
    mo, d, two = int(mo), int(d), len(y) == 2
    # (two digits: up to 68 is this century, as most programs read them)
    y = int(y) + (2000 if int(y) < 69 else 1900) if two else int(y)
    clock = ""
    if t[0] is not None:
        h, mi, sec = int(t[0]), int(t[1]), int(t[2] or 0)
        if t[3]:
            if not 1 <= h <= 12:
                return None
            h = h % 12 + (12 if t[3].lower() == "pm" else 0)
        if h > 23 or mi > 59 or sec > 59:
            return None
        clock = " %02d:%02d:%02d%s" % (h, mi, sec, t[4] or "")
    return (order, y, mo, d, clock, two)


def real_day(y, m, d):
    try:
        datetime.date(y, m, d)
        return True
    except ValueError:
        return False


class Day:
    """a date of an Excel file"""

    def __init__(self, y, m, d, clock=""):
        self.y, self.m, self.d, self.clock = y, m, d, clock

    def __str__(self):
        return "%04d-%02d-%02d%s" % (self.y, self.m, self.d, self.clock)


def plain_text(c):
    if c is None or isinstance(c, str):
        return c
    if isinstance(c, bool):
        return "TRUE" if c else "FALSE"
    if isinstance(c, (int, Decimal)):
        return show_number(c)
    return str(c)


# ---------------------------------------------------------------- a column

def short(x, n=40):
    s = "".join(" " if ord(c) < 32 or c in "\u2028\u2029" else c for c in str(x))
    return s if len(s) <= n else s[: n - 1] + "\u2026"


def plural(n, one, more):
    return "%d %s" % (n, one if n == 1 else more)


def cells_with(rows, most=3):
    """a few cells with their rows: row 17 'ca. 50'"""
    l = ["row %d '%s'" % (r, short(t, 30)) for r, t in rows[:most]]
    return ", ".join(l) + (" and %d more" % (len(rows) - most) if len(rows) > most else "")


class Col:
    """one column: its cells as they are to be stored, its type, and what has to be told about it"""

    def __init__(self, name):
        self.name = name
        self.kind = "text"
        self.cells = []
        self.notes = []      # told whenever the column is used
        self.about = ""      # told in the overview
        self.extra = []      # further columns made from it: (ending, kind, cells)
        self.read = None     # how one more cell of it is read (for a line with totals)


def look(c):
    """what one text can be"""
    if PLAIN.fullmatch(c):
        return ("num", "", int(c), None, "")
    if c.isalpha():
        return ("na",) if c.lower() in NA else ("text",)
    k = number(c)
    if k is not None and k[0] != "code":
        return k
    t = day(c)
    if t is not None:
        return ("day",) + t
    if k is not None:
        return k
    m = CLOCK.fullmatch(c)
    if m:
        return ("clock", Decimal(int(m[1]) * 3600 + int(m[2]) * 60 + int(m[3] or 0)) / 3600)
    return ("na",) if c.strip().lower() in NA else ("text",)


def looks(cells):
    """every cell of a column with what it can be. Numbers and dates of Excel come as they are"""
    memo, out = {}, []
    for i, c in enumerate(cells):
        if i % 50_000 == 0:
            in_time()
        if c is None:
            k = ("empty",)
        elif isinstance(c, str):
            k = memo.get(c)
            if k is None:
                k = look(c)
                if len(memo) < 200_000:
                    memo[c] = k
        elif isinstance(c, Day):
            k = ("day", "ok", c.y, c.m, c.d, c.clock, False)
        elif isinstance(c, bool):
            k = ("text",)
        else:
            k = ("num", "x", c, None, "")
        out.append(k)
    return out


def as_written(c):
    return isinstance(c, str) and not PLAIN.fullmatch(c) and not PLAIN_DEC.fullmatch(c)


def column(name, cells, rows, seen, delimiter):
    """decide what a column is. seen: what the columns of this file say about commas and dots without doubt"""
    col = Col(name)
    q, q_text = quoted(name), quoted(name + "_text")
    ks = looks(cells)
    n = Counter(k[0] for k in ks)
    full = len(ks) - n["empty"] - n["na"]
    nums = n["num"] + n["amb"]
    text = [plain_text(c) for c in cells]
    holes = Counter(text[i].strip() for i, k in enumerate(ks) if k[0] == "na")
    col.cells = text

    if full == 0:
        col.about = "empty" if not n["na"] else "text, nothing but placeholders"
        return col

    # codes: zeros in front, telephone numbers, numbers too long to be exact
    if n["code"] and not (n["code"] * 20 < nums and any(k[0] == "num" and k[1] in ("D", "C") for k in ks)):
        if (n["code"] + nums) * 2 >= full:
            first = next(text[i] for i, k in enumerate(ks) if k[0] == "code")
            why = "zeros in front" if first.lstrip("+-( ")[:1] == "0" else "a telephone number, or more digits than a number holds exactly"
            col.about = "text, codes such as %s" % short(first, 24)
            col.notes.append("%s is text (%s): write its values in quotes, as '%s'." % (q, why, short(first, 24)))
        else:
            col.about = "text"
        return col

    share = nums + n["code"]
    if share * 4 >= full and share and (share * 4 >= full * 3 or n["day"] + n["clock"] < share):
        return numbers(col, q, q_text, cells, rows, ks, n, text, holes, seen, delimiter, full, nums)

    if n["day"] and n["day"] * 4 >= full * 3:
        ds = [(i, k) for i, k in enumerate(ks) if k[0] == "day"]
        unsure = [(i, k) for i, k in ds if k[1] == "?"]
        first = any(k[4] > 12 for _, k in unsure)    # the first number can only be a day
        second = any(k[3] > 12 for _, k in unsure)   # the second number can only be a day
        if unsure and first == second:
            what = short(text[unsure[0][0]], 20)
            why = "some cells put the day first and some the month" if first else "no cell says whether the day or the month comes first"
            col.about = "text, dates such as %s: %s" % (what, why)
            col.notes.append("%s holds dates such as %s as text: %s. Ask the user, or say how you read them." % (q, what, why))
            return col
        vals, wrong = [None] * len(ks), []
        for i, k in ds:
            _, order, y, m, d, clock, _ = k
            if order == "?" and second:
                m, d = d, m
            if real_day(y, m, d):
                vals[i] = "%04d-%02d-%02d%s" % (y, m, d, clock)
            else:
                wrong.append((rows[i], text[i]))
        col.kind, col.cells, col.about = "date", vals, "date as year-month-day"
        i = next((i for i, v in enumerate(vals) if v is not None), None)
        if i is not None and isinstance(cells[i], str) and vals[i] != text[i].strip():
            col.about += ", %s was read as %s" % (short(text[i], 24), vals[i])
            col.notes.append("%s is written %s here, for %s in the file." % (q, vals[i], short(text[i], 24)))
        if any(k[6] for _, k in ds):
            col.about += ", years with two digits"
        zones = {k[5][9:] for _, k in ds if k[5]}
        if len(zones) > 1:
            col.notes.append("%s: the times stand in different time zones (%s)." % (q, ", ".join(z or "none given" for z in sorted(zones)[:4])))
        bad = sorted(wrong + [(rows[i], text[i]) for i, k in enumerate(ks) if k[0] in ("text", "num", "amb", "code", "clock")])
        if bad:
            col.notes.append("%s: %s no date and count%s as empty (%s); as written in %s." % (q, plural(len(bad), "cell is", "cells are"), "s" if len(bad) == 1 else "", cells_with(bad), q_text))
            col.extra.append(("_text", "text", text))
        return col

    if n["clock"] and n["clock"] * 4 >= full * 3:
        i = next(i for i, k in enumerate(ks) if k[0] == "clock")
        col.about = "text, times or durations; %s has them in hours (%s is %s)" % (quoted(name + "_hours"), short(text[i], 12), show_number(ks[i][1]))
        col.notes.append("%s is text; add up %s (hours, %s is %s)." % (q, quoted(name + "_hours"), short(text[i], 12), show_number(ks[i][1])))
        col.extra.append(("_hours", "decimal", [float(k[1]) if k[0] == "clock" else None for k in ks]))
        return col

    if holes:
        col.notes.append("%s: %s stand there as text, not as empty cells." % (q, ", ".join("'%s' (%d)" % (short(h, 12), c) for h, c in holes.most_common(3))))
    same = Counter()
    for t in text:
        if t is not None:
            same[t] += 1
            if len(same) > 2000:
                break
    if len(same) <= 2000:
        low = {}
        for t in same:
            low.setdefault(" ".join(t.lower().split()), []).append(t)
        twins = [v for v in low.values() if len(v) > 1]
        if twins:
            col.notes.append("%s: %s count as different values%s." % (q, " and ".join("'%s'" % short(t, 24) for t in twins[0][:3]), "" if len(twins) == 1 else ", as in %s" % plural(len(twins) - 1, "other case", "other cases")))
    col.about = "text, %d of %d cells are numbers" % (nums, full) if nums else "text"
    return col


def numbers(col, q, q_text, cells, rows, ks, n, text, holes, seen, delimiter, full, nums):
    """a column in which numbers stand"""
    name = col.name
    styles = {k[1] for k in ks if k[0] == "num"} & {"D", "C"}
    seps = {k[1] for k in ks if k[0] == "amb"}
    # what the unclear ones are: 1.234 is 1234 where commas are decimals, and the reverse
    style, guess = "", ""
    if len(styles) == 1:
        style = next(iter(styles))
    elif len(styles) == 2 or len(seps) == 2:
        style = "?" if seps else ""
    elif seps:
        guess = "nothing in the file says otherwise"
        if len(seen) == 1:
            style, guess = next(iter(seen)), "as in the other columns"
        elif delimiter == ";" or (delimiter == "\t" and seps == {","}):
            style = "?"
        else:
            style = "D"
    units = Counter(k[4] for k in ks if k[0] in ("num", "amb") and k[4])

    def read(k):
        if k[0] == "num":
            return k[2]
        if k[0] == "amb" and style in ("D", "C"):
            return k[2] if k[1] == ("." if style == "D" else ",") else k[3]
        return None

    col.read = read
    vals = [read(k) for k in ks]
    unclear = [(rows[i], text[i]) for i, k in enumerate(ks) if k[0] == "amb" and vals[i] is None]
    words = [(rows[i], text[i]) for i, k in enumerate(ks) if k[0] in ("text", "day", "clock", "code")]
    kind = "integer" if all(isinstance(v, int) and abs(v) < 2 ** 63 for v in vals if v is not None) else "decimal"
    if kind == "decimal":
        vals = [None if v is None else float(v) for v in vals]
    mixed = len(units) > 1
    is_number = (nums + n["code"]) * 4 >= full * 3 and not mixed and len(unclear) * 4 < nums

    def example(good):
        i = next((i for i, k in enumerate(ks) if good(k) and vals[i] is not None and as_written(cells[i])), None)
        return None if i is None else "%s was read as %s" % (short(text[i], 20), show_number(vals[i]))

    if unclear:
        c = q_text if is_number else q
        col.notes.append("%s: '%s' can be a decimal or a number with thousands, and nothing in the file says which (%s). num(%s, ',') takes the comma as the decimal sign, num(%s, '.') the dot. Ask the user, or say how you read it." % (q, short(unclear[0][1], 20), plural(len(unclear), "such cell", "such cells"), c, c))
    if is_number:
        col.kind, col.cells, col.about = kind, vals, kind
        if words:
            col.notes.append("%s: %s no number and count%s as empty (%s); as written in %s." % (q, plural(len(words), "cell is", "cells are"), "s" if len(words) == 1 else "", cells_with(words), q_text))
        if words or unclear or guess:
            col.extra.append(("_text", "text", text))
        if holes:
            col.notes.append("%s: %s count as empty." % (q, ", ".join("'%s' (%d)" % (short(h, 12), c) for h, c in holes.most_common(3))))
        say = example(lambda k: k[0] == "amb") or example(lambda k: k[0] == "num" and k[1] == "C") or example(lambda k: True)
        if say:
            col.about += ", " + say
            if guess:
                col.notes.append("%s: %s (%s)." % (q, say, guess))
        if len(styles) == 2:
            col.notes.append("%s: some cells have a comma for decimals and some a dot; each was read by itself." % q)
        if units:
            u, c = units.most_common(1)[0]
            u = "percent" if u == "%" else u
            col.about += ", in " + u
            if c < nums:
                col.notes.append("%s: %s %s, %d no unit." % (q, plural(c, "cell says", "cells say"), u, nums - c))
        return col
    col.about = "text, %d of %d cells are numbers" % (nums, full)
    if mixed:
        l = units.most_common(4)
        col.about = "text, numbers in different units: %s" % ", ".join("%s %d" % (u, c) for u, c in l)
        col.notes.append("%s mixes units (%s): do not add them up as they are. %s and %s hold them apart." % (q, ", ".join(u for u, _ in l), quoted(name + "_number"), quoted(name + "_unit")))
        col.extra = [("_number", kind, vals), ("_unit", "text", [k[4] or None if k[0] in ("num", "amb") else None for k in ks])]
    elif not unclear:
        col.notes.append("%s is text; its numbers are in %s (%s no numbers: %s)." % (q, quoted(name + "_number"), plural(len(words), "cell is", "cells are"), cells_with(words)))
        col.extra = [("_number", kind, vals)]
    return col


# ---------------------------------------------------------------- a table

WORDS = set("abort action add after all alter always analyze and any as asc attach autoincrement before begin between by cascade case cast check collate column commit conflict constraint create cross current current_date current_time current_timestamp database default deferrable deferred delete desc detach distinct do drop each else end escape except exclude exclusive exists explain fail filter first following for foreign from full generated glob group groups having if ignore immediate in index indexed initially inner insert instead intersect into is isnull join key last left like limit match materialized natural no not nothing notnull null nulls of offset on or order others outer over partition plan pragma preceding primary query raise range recursive references regexp reindex release rename replace restrict returning right rollback row rows savepoint select set table temp temporary then ties to transaction trigger unbounded union unique update using vacuum values view virtual when where window with without rowid oid _rowid_".split())


def quoted(name):
    return name if re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", name) and name.lower() not in WORDS else '"%s"' % name.replace('"', '""')


def clean_name(s, n):
    s = " ".join("".join(" " if ord(c) < 32 or c in '"\u2028\u2029' else c for c in plain_text(s) or "").split())[:60].strip()
    return s if s and s.lower() not in ("rowid", "oid", "_rowid_") else "column%d" % n if not s else s + "_2"


def one_of_its_own(name, taken):
    base, k = name, 2
    while name.lower() in taken:
        name = "%s_%d" % (base, k)
        k += 1
    taken.add(name.lower())
    return name


def table_name(s, taken):
    t = re.sub(r"\W+", "_", s, flags=re.UNICODE).strip("_")[:40] or "table_1"
    if t[0].isdigit() or t.lower() in WORDS or t.lower().startswith("sqlite"):
        t = "t_" + t
    return one_of_its_own(t, taken)


TOTAL = re.compile(r"(?:(?:grand |sub ?-?)?totals?|sums?|summen?|gesamt(?:summe|betrag)?|insgesamt|zwischensumme|endsumme|(?:gesamt|teil|zwischen)?ergebnis(?:se)?|overall|totale|totaal|suma|somme|итого|всего)\b|[\u03a3\u2211]|合[计計]|[总總小][计計]", re.I)
WITHIN = re.compile(r"\b(?:%s)" % TOTAL.pattern, re.I)


# lines that say something about the rows above without adding them up, by what they are called: what they hold ("": not worked out here)
STATS = [(what, re.compile(r"(?:(?:%s)(?!\w)|%s)" % (words, signs), re.I)) for what, words, signs in (
    ("average", r"averages?|avg|mean|mittel(?:wert)?|(?:im )?(?:durch)?schnitt(?:swert)?|\u00f8|moyenne|media|promedio|m\u00e9dia|gemiddelde?|medel(?:v\u00e4rde)?|gennemsnit|gjennomsnitt|\u015brednia|\u0441\u0440\u0435\u0434\u043d\w+", "[\u2205\u2300]|\u5e73\u5747\u503c?"),
    ("largest value", r"max(?:imum|imal(?:wert)?)?|h\u00f6chst(?:er )?wert|gr\u00f6\u00dfter wert|m\u00e1x(?:imo)?|massimo|highest|largest|\u043c\u0430\u043a\u0441\w*", "\u6700\u5927\u503c?"),
    ("smallest value", r"min(?:imum|imal(?:wert)?)?|(?:tiefst|niedrigst|kleinst)(?:er )?wert|m\u00edn(?:imo)?|minimo|lowest|smallest|\u043c\u0438\u043d\w*", "\u6700\u5c0f\u503c?"),
    ("median", r"median[eo]?|mediana|zentralwert|\u043c\u0435\u0434\u0438\u0430\u043d\u0430", "\u4e2d\u4f4d\u6570"),
    ("count", r"count|anzahl|aantal|antal|liczba|\u043a\u043e\u043b\u0438\u0447\u0435\u0441\u0442\u0432\u043e", "\u8ba1\u6570"),
    ("", r"std|std\.? ?dev(?:iation)?|st\.? ?dev|sd|standard ?(?:deviation|abweichung)|stdabw|varian(?:ce|z)|range|spannweite|percentiles?|quartiles?|quartile?", "\u03c3"),
)]
ANY = re.compile(r"\s*(?:%s)" % "|".join(x.pattern for _, x in STATS), re.I)
ALL = re.compile(r"(?:all|all[er][srn]?|everything|everyone|combined|together|altogether|zusammen|world|tous|toutes|todos|todas|tutt[ie]|alla|\u0432\u0441\u0435)(?!\w)|\u5168[\u90e8\u4f53]", re.I)
LAST = 12       # so many rows at the end of a table are looked at for lines that sum it up


def blank(c):
    return c is None or (isinstance(c, str) and not c.strip())


def total_label(row, everywhere):
    """what a row calls itself if that sounds like a total: (the text, how sure). 2: it says nothing but that; 1: it begins with it and
    is short (Total North, but also Total Care Shampoo); 0: the word stands somewhere in it.
    everywhere: not only its first text, and not only as the first word"""
    first = True
    for c in row:
        if blank(c):
            continue
        if isinstance(c, str):
            w = c.strip().rstrip(":").strip()
            m = TOTAL.match(w) if first and len(w) <= 40 else None
            if m and (m.end() == len(w) or (w[m.end()] in " (" and len(w.split()) <= 3)):
                return w, 2 if m.end() == len(w) else 1
            if everywhere and len(w) <= 200 and WITHIN.search(w):
                return w, 0
        if not everywhere:
            return None
        first = False
    return None


def summary_label(row):
    """what a row calls itself if that sounds like an average, a maximum and the like: (the text, what it holds). None: it does not"""
    for c in row:
        if c is not None and c != "" and not blank(c):
            break
    else:
        return None
    if not isinstance(c, str) or not ANY.match(c):
        return None
    w = c.strip().rstrip(":.").strip()
    if len(w) > 40:
        return None
    for what, words in STATS:
        m = words.match(w)
        if m and (m.end() == len(w) or w[m.end()] in " (." and len(w.split()) <= 4):
            return w, what
    return None


def summary(what, cells):
    """the average, the maximum ... of these cells; None: there are fewer than two numbers"""
    in_time()
    l = [v for v in cells if v is not None]
    if len(l) < 2 or not what:
        return None
    if what == "average":
        return as_decimal(math.fsum(map(float, l)) / len(l))
    if what == "median":
        l.sort()
        return (as_decimal(l[(len(l) - 1) // 2]) + as_decimal(l[len(l) // 2])) / 2
    return Decimal(len(l)) if what == "count" else as_decimal(max(l) if what == "largest value" else min(l))


def as_shown(got, exact):
    """is `got` that number, rounded to the digits it has?"""
    return exact is not None and abs(got - exact) <= Decimal(5).scaleb(min(0, got.as_tuple().exponent) - 1) + abs(exact) * Decimal("1e-13")


class Table:
    def __init__(self, name, source):
        self.name = name
        self.source = source
        self.cols = []       # (name, kind, cells)
        self.rows = []       # the number of each row in its file
        self.notes = []      # told in the overview
        self.warn = []       # told whenever the table is used
        self.about = {}
        self.colnotes = {}


def names_in(head, below):
    """is this row the names of the columns?"""
    cells = [c for c in head if not blank(c)]
    kinds = [look(c.strip())[0] if isinstance(c, str) else "" for c in cells]
    words = [c for c, k in zip(cells, kinds) if k in ("text", "na")]
    if not words:
        return False
    if len(words) == len(cells):
        # words over words: names, unless the row stands there again or says the same thing twice and more
        low = [w.strip().lower() for w in words]
        return not (len(set(low)) * 2 < len(low)) and not any(r == head for r in below[:50])
    # years, dates or running numbers as names: Product, 2022, 2023
    rest = [plain_text(c).strip() for c, k in zip(cells, kinds) if k not in ("text", "na")]
    if head[next(i for i, c in enumerate(head) if not blank(c))] is not words[0] or len(set(rest)) < len(rest):
        return False
    if all(DIGITS.fullmatch(r) for r in rest):
        l = [int(r) for r in rest]
        return all(1900 <= x <= 2100 for x in l) or (len(l) > 2 and all(b - a == 1 for a, b in zip(l, l[1:])))
    return all(day(r) is not None for r in rest)


def sums_above(sums, nums, here, cols):
    """for each column with numbers and each line that may hold totals: the sum of all rows above and how many they are, the same since
    the line before that may hold totals (of several such lines in a row: before the first of them), and the last number above"""
    out = {}
    for j, col in cols.items():
        if col.kind not in ("integer", "decimal"):
            continue
        out[j], k, whole, n, before = {}, 0, Decimal(0), 0, None
        old, last, at = (Decimal(0), 0), (Decimal(0), 0), 0
        with localcontext() as x:
            x.prec = 60
            for i in sums:
                while k < len(here) and here[k] < nums[i]:
                    v = col.cells[k]
                    if v is not None:
                        before = as_decimal(v)
                        whole += before
                        n += 1
                    k += 1
                    if k % 50_000 == 0:
                        in_time()
                if k > at:
                    old, last, at = last, (whole, n), k
                out[j][i] = (whole, n, whole - old[0], n - old[1], before)
    return out


def readings(col, c):
    """what a cell of a line below the table can be as a number: 1.234 is two, where the column does not say which"""
    if col.kind not in ("integer", "decimal") or c is None:
        return []
    k = looks([c])[0]
    v = col.read(k)
    return [as_decimal(x) for x in ([v] if v is not None else k[2:4] if k[0] == "amb" else []) if x is not None]


OWN = object()


def kinds_of(c):
    return "" if blank(c) else look(c.strip())[0] if isinstance(c, str) else "text" if isinstance(c, bool) else "day" if isinstance(c, Day) else "num"


def a_year(c):
    return not blank(c) and not isinstance(c, (bool, Day)) and YEAR.fullmatch(plain_text(c).strip()) is not None


def names_below(first, second, below):
    """is `second` a second row of names, as in 2023 (over two columns) and below it Q1, Q2? It names columns that have no name yet, and
    numbers stand under them"""
    if any(kinds_of(c) not in ("", "text") and not a_year(c) for c in first + second) or sum(not blank(c) for c in second) < 2:
        return False
    new = [j for j in range(len(first)) if blank(first[j]) and not blank(second[j]) and any(not blank(c) for c in first[:j])]
    under = {j: next((r[j] for r in below if not blank(r[j])), None) for j in new}
    return bool(new) and all(kinds_of(c) in ("num", "amb") and not (a_year(second[j]) and a_year(c)) for j, c in under.items())


def tables_in(rows, nums, sparse):
    """where in these rows a table begins: at the first one, and where an empty line is followed by names that stand over numbers in a
    column that has numbers above, too. sparse: empty lines are not among the rows"""
    full = [i for i, r in enumerate(rows) if any(not blank(c) for c in r)]
    # (where empty lines stand between the rows of one table, words after one are no names yet: West, open)
    out, loose = [0], False
    for k in range(1, len(full)):
        i = full[k]
        if i - full[k - 1] == 1 and not (sparse and nums[i] - nums[i - 1] > 1):
            continue
        # (a title of its own may stand above the names)
        h = k
        while h < len(full) - 1 and h < k + 3 and sum(not blank(c) for c in rows[full[h]]) < 2:
            h += 1
        head, below = rows[full[h]], [rows[x] for x in full[h + 1 : h + 6]]
        if out[-1] >= i or sum(not blank(c) for c in head) < 2 or any(kinds_of(c) not in ("", "text") and not a_year(c) for c in head):
            loose = True
            continue
        above = [rows[x] for x in full[max(0, k - 20) : k] if x >= out[-1]]
        number = lambda rs, j: any(kinds_of(r[j]) in ("num", "amb", "day") for r in rs)
        if (h > k or not loose) and any(kinds_of(head[j]) == "text" and number(below, j) and number(above, j) for j in range(len(head))) or any(head == r and any(number(below, j) for j in range(len(head))) for r in rows[out[-1] : min(i, out[-1] + 6)]):
            out.append(i)
            loose = False
    return out


def below_each_other(tables, source):
    """several tables of one sheet or file: each says so"""
    if len(tables) > 1:
        what = "%s holds %d tables, one below the other: %s." % ("S" + source[1:] if source.startswith("sheet ") else source, len(tables), ", ".join("%s (rows %d to %d)" % (quoted(t.name), t.rows[0], t.rows[-1]) if t.rows else quoted(t.name) for t in tables))
        for t in tables:
            t.warn.insert(0, what)


def as_much_as_the_rest(t):
    """a first or last row under any name (Germany) that is as much as all others together may be their total"""
    said = {}
    for name, kind, cells in t.cols:
        # (one of the two is not 0, and so are three others and more)
        if kind not in ("integer", "decimal") or not (cells and (cells[0] or cells[-1])) or sum(1 for _ in islice(filter(None, cells), 4)) < 4:
            continue
        in_time()
        whole = math.fsum(map(float, filter(None, cells)))
        for at in (0, -1):
            x = float(cells[at] or 0)
            if x and abs(whole - 2 * x) <= 1e-9 * abs(x):
                said.setdefault(at, []).append(quoted(name))
    for at, l in said.items():
        n = t.rows[at]
        t.warn.append("Row %d of %s is as much as all other rows together (%s): if it is their total, leave it out of sums with rowid <> %d." % (n, quoted(t.name), ", ".join(l[:4]), n))


def lines_below(rows, nums):
    """how many rows at the end are words about the table, and none of its own: an empty line stands above them, and each is a sentence in its first
    cell. (A comma in it makes two cells of it in a text file. Of a table with one column nothing tells them apart)"""
    size = Counter(sum(not blank(c) for c in r) for r in rows[:300] if any(not blank(c) for c in r))
    usual = max(size.items(), key=lambda x: (x[1], x[0]))[0] if size else 0
    n = 0
    for i in range(len(rows) - 1, 0, -1):
        full = [c for c in rows[i] if not blank(c)]
        if full:
            if not (len(full) < usual and full == rows[i][: len(full)] and all(isinstance(c, str) and kinds_of(c) == "text" for c in full) and len(full[0].strip()) >= 20):
                break
            # (is there an empty line right above it?)
            n = len(rows) - i if nums[i] - nums[i - 1] > 1 or all(blank(c) for c in rows[i - 1]) else n
    else:
        return 0
    return n


def build(name, source, rows, nums, delimiter, lost=None):
    """a table from raw rows (lists of equal length, nums: their numbers in the file). lost: why the names of its columns are not known"""
    t = Table(name, source)
    below = lines_below(rows, nums)
    if below:
        under, at = zip(*[(short(", ".join(c.strip() for c in r if not blank(c)), 90), n) for r, n in zip(rows[-below:], nums[-below:]) if any(not blank(c) for c in r)])
        t.notes.append("%s below the table and %s not in it: %s." % ("row %d stands" % at[0] if len(at) == 1 else "rows %d to %d stand" % (at[0], at[-1]), "is" if len(at) == 1 else "are", " / ".join(under[:3]).rstrip(".")))
        rows, nums = rows[:-below], nums[:-below]
    keep = [i for i, r in enumerate(rows) if not all(blank(c) for c in r)]
    if not keep:
        return None
    rows, nums = [rows[i] for i in keep], [nums[i] for i in keep]
    size = Counter(sum(not blank(c) for c in r) for r in rows[:300])
    usual = max(size.items(), key=lambda x: (x[1], x[0]))[0]
    least = 1 if usual == 1 else max(2, (usual * 6 + 9) // 10)
    over = []
    start = next((i for i, r in enumerate(rows[:300]) if sum(not blank(c) for c in r) >= least), 0)
    if start:
        above = " / ".join(short(", ".join(plain_text(c).strip() for c in r if not blank(c)), 90) for r in rows[: min(start, 3)])
        # (a line of a text file with fewer cells than the names, Account and its number, names no groups of columns)
        wide = lambda r: max((j + 1 for j, c in enumerate(r) if c is not None), default=0)
        over = rows[start - 1] if not delimiter or wide(rows[start - 1]) >= wide(rows[start]) else []
        t.notes.append("%s above the table and %s not in it: %s." % ("row %d stands" % nums[0] if start == 1 else "rows %d to %d stand" % (nums[0], nums[start - 1]), "is" if start == 1 else "are", above))
        rows, nums = rows[start:], nums[start:]
    if lost:
        first = [None] * len(rows[0])
        t.warn.append(lost)
    elif len(rows) > 2 and names_below(rows[0], rows[1], rows[2:22]):
        over = rows[0]
        first, rows, nums = [a if blank(b) else b for a, b in zip(rows[0], rows[1])], rows[2:], nums[2:]
    elif names_in(rows[0], rows[1:200]):
        first, rows, nums = rows[0], rows[1:], nums[1:]
    else:
        first = [None] * len(rows[0])
        t.warn.append("%s has no names in its first row, so its columns are called column1, column2 and so on." % quoted(t.name))
    # (a column without a name and without a cell is no column)
    used = [j for j in range(len(first)) if not blank(first[j]) or any(not blank(r[j]) for r in rows)]
    if len(used) > COLS_MOST:
        raise Told("%s has %d columns. At most %d can be read." % (source, len(used), COLS_MOST))
    # lines with totals are read last: they would count twice. In a long table only its end is looked at in every cell
    far = max(0, len(rows) - 1000) if len(rows) > 200_000 else 0
    sums = {i: l for i, r in enumerate(rows) for l in [total_label(r, i >= far)] if l is not None} if len(rows) > 2 else {}
    end = len(rows) - 1
    if len(rows) > 3 and end not in sums and not any(isinstance(c, str) and look(c.strip())[0] == "text" for c in rows[end]) and any(isinstance(c, str) and look(c.strip())[0] == "text" for c in rows[end - 1]):
        # (the last row has numbers and no name, unlike the one above it)
        sums[end] = ("", 0)
    if len(sums) == len(rows):
        sums = {}
    # and lines with an average, a maximum and the like; at the end also one that is called All regions
    tail, stats = max(1, len(rows) - LAST), {}
    if len(rows) > 2:
        for i, r in enumerate(rows):
            l = summary_label(r) if i and i not in sums else None
            if l is not None:
                stats[i] = l
        for i in range(tail, len(rows)):
            c = next((c for c in rows[i] if not blank(c)), None)
            if i not in sums and i not in stats and isinstance(c, str) and len(c) <= 40 and ALL.match(c.strip()) and (len(c.split()) <= 3 or i == end):
                sums[i] = (c.strip(), 1)
        if len(sums) + len(stats) == len(rows) or len(stats) > max(50, len(rows) // 2):
            stats = {i: l for i, l in stats.items() if i >= tail and len(sums) + len(stats) < len(rows)}
    trimmed = [0]

    def tidy(c):
        if not isinstance(c, str):
            return c
        s = c.strip()
        trimmed[0] += s != c and s != ""
        return s or None

    body = [i for i in range(len(rows)) if i not in sums and i not in stats]
    raw = {}
    for j in used:
        in_time()
        raw[j] = [tidy(rows[i][j]) for i in body]
    # what the columns say about commas and dots without doubt
    seen = set()
    for cells in raw.values():
        for c in cells[:5000]:
            if isinstance(c, str) and as_written(c) and not c.isalpha():
                k = number(c)
                if k and k[0] == "num" and k[1] in ("D", "C"):
                    seen.add(k[1])
            elif isinstance(c, str) and "." in c and PLAIN_DEC.fullmatch(c) and (number(c) or ("",))[0] == "num":
                seen.add("D")
    taken = set()
    names = {j: one_of_its_own(clean_name(first[j], j + 1), taken) for j in used}
    here = [nums[i] for i in body]
    cols = {j: column(names[j], raw[j], here, seen, delimiter) for j in used}
    # a row of names above the names: 2023 over the first Q1 and Q2, 2024 over the second
    groups, group = {}, None
    if sum(not blank(c) for c in over) > 1 and not all(blank(c) for c in first):
        # (a name that goes over both rows belongs to nothing but itself)
        over = [OWN if not blank(o) and plain_text(o).strip() == plain_text(f).strip() else o for o, f in zip(over, first)] if all(not blank(f) for f, o in zip(first, over) if not blank(o)) else over
        for j in range(len(first)):
            group = None if over[j] is OWN else group if blank(over[j]) else short(plain_text(over[j]).strip(), 30)
            if group and j in names:
                groups.setdefault(group, []).append(j)
        t.notes.append("the row above the names says what they belong to: %s." % "; ".join("%s: %s" % (g, ", ".join(quoted(names[j]) for j in l[:12]) + (" and %d more" % (len(l) - 12) if len(l) > 12 else "")) for g, l in list(groups.items())[:20]))
    # is a line with totals one? Then it is left out; else it stays and is pointed out
    back, named, gone = [], [], set()
    above = sums_above(sorted([*sums, *stats]), nums, here, cols) if sums else {}
    for i, (label, sure) in sorted(sums.items()):
        fits, off = 0, []
        # (a sum of one row is only believed where the line is named after it: North, then Total North)
        rest = TOTAL.sub("", label, count=1).strip(" :()").lower() if sure == 1 else ""
        only = sure == 2 or bool(rest) and i > 0 and any(isinstance(c, str) and rest in c.lower() for c in rows[i - 1])
        for j, col in cols.items():
            l = readings(col, tidy(rows[i][j]))
            if not l:
                continue
            whole, n, part, m, before = above[j][i]
            got = next((x for x in l if x in (whole, part)), l[0])
            # (one that only has the word somewhere in it, or none, is a total if it adds up two rows and more)
            if got == whole and (only or n > 1) or got == part and (only or m > 1):
                fits += got != 0
            elif before is None or got != before + 1:
                off.append("Its %s is %s, while the rows above add up to %s." % (quoted(col.name), show_number(got), show_number(whole)))
        what = "Row %d of %s (%s)" % (nums[i], quoted(t.name), "'%s'" % short(label, 40) if label else "without a name")
        if fits and (only or fits >= len(off)):
            gone.add(i)
            t.warn.append(" ".join([what + " holds the sums of the rows above and was left out."] + off[:2]))
        else:
            back.append(i)
            if not label and off:
                t.warn.append("%s, unlike the one above it: see whether it belongs into a sum." % what.replace(" (without a name)", " has no name"))
            if label and off and (sure or i == end):
                named.append(i)
                if len(named) <= 5:
                    t.warn.append(" ".join([what + (" looks like a line with totals: leave it out of sums with rowid <> %d." % nums[i] if sure == 2 else " may be a line with totals or not: see whether it belongs into a sum.")] + off[:2]))
    if len(named) > 5:
        t.warn.append("%s has %d rows named like totals (%s) that are not the sums of the rows above them: see whether they belong into a sum." % (quoted(t.name), len(named), ", ".join("%d" % nums[i] for i in named[:8]) + (" and more" if len(named) > 8 else "")))
    # the same for averages and the like. Some only show what they are by the lines beside them: Max may be a person
    later, marks = [], sorted([*sums, *stats])
    for i, (label, what) in sorted(stats.items()):
        at, prev = bisect_left(here, nums[i]), i - 1
        while prev in sums or prev in stats:
            prev -= 1
        k = bisect_left(marks, prev + 1) - 1
        since = bisect_left(here, nums[marks[k]]) if k >= 0 else 0
        fits = off = 0
        for j, col in cols.items():
            l = readings(col, tidy(rows[i][j]))
            if not l:
                continue
            if any(as_shown(got, x) for x in [summary(what, col.cells[a:at]) for a in ({0, since} if i >= tail else {since})] for got in l):
                fits += 1
            else:
                off += 1
        n = at - since if i < tail else at
        if fits and fits >= off and (fits > 1 or n > 2 or i >= tail) and (fits > 1 or label.lower() not in ("max", "min")):
            gone.add(i)
            t.warn.append("Row %d of %s ('%s') holds the %s of the rows above and was left out." % (nums[i], quoted(t.name), short(label, 40), what))
        else:
            later.append((i, label, what, fits, off))
    for x in later + later[::-1]:
        i, label, what, fits, off = x
        if i not in gone and (fits or not what) and i >= tail and (i - 1 in gone or i + 1 in gone):
            gone.add(i)
            t.warn.append("Row %d of %s ('%s') stands among lines that sum the table up and was left out." % (nums[i], quoted(t.name), short(label, 40)))
    for i, label, what, fits, off in later:
        if i in gone:
            continue
        back.append(i)
        if i >= tail and (fits or off):
            t.warn.append("Row %d of %s ('%s') looks like a line about the rows above and not like a row of its own: if so, leave it out of sums with rowid <> %d." % (nums[i], quoted(t.name), short(label, 40), nums[i]))
    if back:
        # read once more, with these rows in it
        body = sorted(body + back)
        here = [nums[i] for i in body]
        cols = {j: column(names[j], [tidy(rows[i][j]) for i in body], here, seen, delimiter) for j in used}
    t.rows = here
    if trimmed[0]:
        t.notes.append("spaces at the edge of cells were taken off.")
    for j, col in cols.items():
        t.cols.append((col.name, col.kind, col.cells))
        t.about[col.name] = col.about or col.kind
        # (where a name stands there twice, only the row above tells one from the other)
        if sum(not blank(c) and clean_name(c, 0) == clean_name(first[j], 0) for c in first) > 1:
            col.notes += ["%s stands under '%s' in the file." % (quoted(col.name), g) for g, l in groups.items() if j in l]
        t.colnotes[col.name] = col.notes
        for end, kind, cells in col.extra:
            n = one_of_its_own(col.name + end, taken)
            t.cols.append((n, kind, cells))
            t.colnotes[n] = col.notes if end != "_hours" else []
    as_much_as_the_rest(t)
    return t


# ---------------------------------------------------------------- text files

def lines(path, enc):
    """the lines of a text file, each at most LINE_MOST letters: a file of one endless line is given up while reading"""
    dec = codecs.getincrementaldecoder(enc)("strict" if enc != "cp1252" else "replace")
    rest, no, first, mac = "", 1, True, False
    with open(path, "rb") as f:
        while True:
            b = f.read(1 << 20)
            in_time()
            part = dec.decode(b, final=not b)
            if first:
                part, first = part.lstrip("\ufeff"), False
                # (files of old Macs end their lines with \r alone, but for one that another program put below)
                pairs = part.count("\r\n")
                mac = part.count("\r") - pairs > part.count("\n") and "\r" in part[:-1]
            ls = (rest + part).replace("\r\n", "\n")
            ls = (ls.replace("\r", "\n") if mac else ls).split("\n")
            rest = ls.pop()
            for l in ls:
                if len(l) > LINE_MOST:
                    break
                no += 1
                yield l + "\n"
            if len(rest) > LINE_MOST or any(len(l) > LINE_MOST for l in ls):
                raise Told("Line %d is longer than %d letters. This is not a table." % (no, LINE_MOST))
            if not b:
                break
    if rest:
        yield rest


CONTROLS = bytes(x for x in list(range(32)) + [127] if x not in (9, 10, 12, 13))


def encoding(path):
    with open(path, "rb") as f:
        b = f.read(65536)
    if b[:2] in (b"\xff\xfe", b"\xfe\xff"):
        return "utf-16"
    if b.count(b"\0"):
        half = max(1, len(b) // 2)
        if b[1::2].count(b"\0") > half * 0.6:
            return "utf-16-le"
        if b[::2].count(b"\0") > half * 0.6:
            return "utf-16-be"
        return None
    # (a text holds hardly any control characters)
    if len(b.translate(None, CONTROLS)) + max(2, len(b) // 100) < len(b):
        return None
    return "utf-8"


def between(sample, tab):
    """what stands between the cells"""
    sample = list(sample)
    # (every comma stands between two digits: 3,50)
    tenths = not any(re.search(r"(?<!\d),|,(?!\d)", x.rstrip("\r\n")) for x in sample)
    best, score = "\t" if tab else ",", (0.0, 0)
    for d in ("\t", ";", ",", "|"):
        try:
            rs = [r for r in csv.reader(sample, delimiter=d) if any(c.strip() for c in r)]
        except csv.Error:
            continue
        wide = Counter(len(r) for r in rs if len(r) > 1)
        if not wide:
            continue
        width, often = wide.most_common(1)[0]
        s = (often / len(rs), width + (1000 if tab and d == "\t" else 0))
        # (one sign parts all lines alike: another one that does not, or that only stands within numbers, is a part of the cells)
        if best != d and score[0] == 1.0 and (s[0] < 1.0 or d == "," and tenths):
            continue
        if s[0] > score[0] + 0.1 or (s[0] > score[0] - 0.1 and s[1] > score[1]):
            best, score = d, s
    return best


def cells_of(path, enc, d, skip, source, **how):
    """the rows of a file and the line each begins in"""
    rows, nums, cells, at = [], [], 0, 0
    it = lines(path, enc)
    for _ in range(skip):
        next(it, None)
    rd = csv.reader(it, delimiter=d, **how)
    try:
        for r in rd:
            cells += len(r)
            if cells > CELLS_MOST:
                raise Told("%s has more than %d cells. That is too much to read at once: split it, or put it into a SQLite file." % (source, CELLS_MOST))
            if rd.line_num - at > 300:
                raise csv.Error("the quote in line %d is never closed" % (at + 1 + skip))
            rows.append(r)
            nums.append(at + 1 + skip)
            at = rd.line_num
    except csv.Error as e:
        s = str(e)
        if "unexpected end" in s or "field larger" in s:
            s = "the quote in line %d is never closed" % (at + 1 + skip)
        elif "line " not in s:
            s = "line %d: %s" % (rd.line_num + skip, s)
        raise csv.Error(s)
    return rows, nums


def line_by_line(path, enc, d, source):
    """a file whose quotes are broken: each line by itself, so that one bad line spoils only itself"""
    rows, nums, cells = [], [], 0
    for no, l in enumerate(lines(path, enc), 1):
        try:
            r = next(csv.reader([l], delimiter=d), [])
        except csv.Error:
            r = l.rstrip("\n").split(d)
        cells += len(r)
        if cells > CELLS_MOST or max(map(len, r), default=0) > FIELD_MOST:
            raise Told("%s is too large, or no table." % source)
        rows.append([c.rstrip("\n") for c in r])
        nums.append(no)
    return rows, nums


def read_csv(path, source, name, tab, taken):
    enc = encoding(path)
    if enc is None:
        raise Told("%s is no table: it holds bytes that are no text." % source)
    csv.field_size_limit(FIELD_MOST)
    notes = []
    try:
        return csv_with(path, source, name, tab, enc, notes, taken)
    except UnicodeError:
        if enc != "utf-8":
            raise Told("%s could not be read as text." % source)
    notes.append("the file is not in UTF-8 and was read as Windows-1252: see whether letters such as \u00e4 or \u00e9 are right.")
    return csv_with(path, source, name, tab, "cp1252", notes, taken)


def csv_with(path, source, name, tab, enc, notes, taken):
    sample = [l for _, l in zip(range(200), lines(path, enc))]
    if not any(l.strip() for l in sample):
        raise Told("%s is empty." % source)
    m = re.fullmatch(r"sep=(.)\s*", sample[0], re.I)
    d, skip = (m[1], 1) if m else (between(sample, tab), 0)
    try:
        rows, nums = cells_of(path, enc, d, skip, source, strict=True)
    except csv.Error as e:
        why = str(e)
        try:
            rows, nums = cells_of(path, enc, d, skip, source, strict=True, escapechar="\\", doublequote=False)
        except csv.Error:
            rows, nums = line_by_line(path, enc, d, source)
            notes.append("the quotes or line ends in this file are broken (%s), so it was read line by line; look at the rows there." % why)
    if not any(c.strip() for r in rows for c in r):
        raise Told("%s holds no table: every cell is empty." % source)
    most = max(map(len, rows))
    empty = any(not any(c.strip() for c in r) for r in rows) and most * len(rows) <= CELLS_MOST * 2
    begin = tables_in([r + [None] * (most - len(r)) for r in rows], nums, False) if empty else [0]
    out = [csv_table(name if a == 0 else table_name(name, taken), source, rows[a:b], nums[a:b], d) for a, b in zip(begin, begin[1:] + [len(rows)])]
    below_each_other(out, source)
    for t in out:
        t.warn += [n[:1].upper() + n[1:] for n in notes]
    return out


def csv_table(name, source, rows, nums, d):
    wide = Counter(len(r) for r in rows if any(c.strip() for c in r))
    usual = max(wide.items(), key=lambda x: (x[1], x[0]))[0]
    most = max(wide)
    if most > max(COLS_MOST, usual * 4 + 50):
        raise Told("%s has a line with %d cells. This is not a table." % (source, most))
    full = [i for i, r in enumerate(rows[: len(rows) - lines_below(rows, nums)]) if any(c.strip() for c in r)]
    head = next((i for i in full if len(rows[i]) >= usual), full[0])
    top = max(usual, len(rows[head]))
    few = [nums[i] for i in full if len(rows[i]) < usual and i > head]
    many = [nums[i] for i in full if len(rows[i]) > top and i > head and any(c.strip() for c in rows[i][top:])]
    # fewer names than cells in every line: they stand over the wrong columns. A comma in a number does that (1,50 without quotes)
    k, lost = full.index(head), None
    if k:
        names, cells = rows[full[k - 1]], rows[head]
        values = [c for c in cells if kinds_of(c) in ("num", "amb", "day", "clock")]
        if full[k - 1] == head - 1 and 2 <= len(names) < usual and all(kinds_of(c) == "text" for c in names) and any(not a_year(c) for c in values) and any(c.strip() for c in cells[len(names):]):
            lost = "The first line of %s has %d names (%s) and the others have %d cells, so the names stand over the wrong columns and are not used: the columns are called column1 to column%d. A %s inside a number or a text without quotes does that (1,50 becomes 1 and 50): see which columns belong together before you add anything up." % (
                quoted(name), len(names), ", ".join(short(c, 30) for c in names[:12]), usual, most, {",": "comma", ";": "semicolon", "\t": "tab"}.get(d, d))
            rows, nums, full = rows[head:], nums[head:], [i - head for i in full[k:]]
            head = 0
    t = build(name, source, [r + [None] * (most - len(r)) for r in rows], nums, d, lost)
    if few:
        t.warn.append("%s: %s fewer cells than the others (first: line %d); the missing ones are empty." % (quoted(t.name), plural(len(few), "line has", "lines have"), few[0]))
    if many:
        t.warn.append("%s: %s more cells than there are columns (first: line %d), so cells there can stand in the wrong column. A %s inside a cell without quotes does that." % (quoted(t.name), plural(len(many), "line has", "lines have"), many[0], {",": "comma", ";": "semicolon", "\t": "tab"}.get(d, d)))
    return t


# ---------------------------------------------------------------- Excel

class Zip:
    """an Excel file: a zip whose sizes are counted, not believed"""

    def __init__(self, path, source):
        self.source = source
        self.left = UNPACKED_MOST
        try:
            self.z = zipfile.ZipFile(path)
            names = self.z.namelist()
        except (zipfile.BadZipFile, ValueError, OSError, NotImplementedError, KeyError, EOFError) as e:
            raise Told("%s is damaged (%s)." % (source, short(e, 80)))
        if len(names) > 20_000:
            raise Told("%s holds %d files. This is not a workbook." % (source, len(names)))
        self.names = {n.replace("\\", "/").lstrip("/").lower(): n for n in names}

    def parse(self, name, start, end, data):
        n = self.names.get(name.lower())
        if n is None:
            return False
        p = expat.ParserCreate()
        p.buffer_text = True
        p.buffer_size = 1 << 16
        depth = [0]

        def no(*a):
            raise Told("%s was not read: its XML declares things of its own (a DOCTYPE), which no workbook does." % self.source)

        def begin(tag, a):
            depth[0] += 1
            if depth[0] > 60:
                raise Told("%s is damaged: its XML is nested too deep." % self.source)
            start(tag.rsplit(":", 1)[-1], a)

        def finish(tag):
            depth[0] -= 1
            end(tag.rsplit(":", 1)[-1])

        p.StartDoctypeDeclHandler = no
        p.EntityDeclHandler = no
        p.StartElementHandler = begin
        p.EndElementHandler = finish
        p.CharacterDataHandler = data
        try:
            with self.z.open(n) as f:
                while True:
                    b = f.read(1 << 18)
                    self.left -= len(b)
                    if self.left < 0:
                        raise Told("%s unpacks to more than %d MB and was not read." % (self.source, UNPACKED_MOST // 1_000_000))
                    in_time()
                    p.Parse(b, not b)
                    if not b:
                        return True
        except (zipfile.BadZipFile, expat.ExpatError, EOFError, RuntimeError, NotImplementedError, OSError, zipfile.zlib.error) as e:
            raise Told("%s is damaged or locked (%s: %s)." % (self.source, short(name, 60), short(e, 80)))


DATE_IDS = {14, 15, 16, 17, 22, 27, 28, 29, 30, 31, 34, 35, 36, 50, 51, 52, 53, 54, 55, 56, 57, 58}
TIME_IDS = {18, 19, 20, 21, 32, 33, 45, 46, 47}


def format_kind(code):
    """what Excel's number format shows: date, time, percent, zeros:<n>, or nothing special"""
    c = re.sub(r'"[^"]*"|\\.|_.|\*.|\[(?!h+\]|m+\]|s+\])[^\]]*\]', "", code.split(";")[0], flags=re.I).strip()
    if re.fullmatch(r"0{2,}", c):
        return "zeros:%d" % len(c)
    if "%" in c:
        return "percent"
    low = c.lower()
    if low == "general" or low == "standard" or low == "@":
        return ""
    if re.search(r"y|d", low) or "mmm" in low:
        return "date"
    return "time" if re.search(r"h|s", low) else ""


def excel_day(v, old):
    """a date from Excel's count of days"""
    n = Decimal(v)
    if n < 0 or n > 2_958_466:
        return None
    whole = int(n)
    secs = int(((n - whole) * 86400).to_integral_value(rounding=ROUND_HALF_UP))
    if secs >= 86400:
        whole, secs = whole + 1, 0
    if old:
        base = datetime.date(1904, 1, 1)
    elif whole == 60:
        # (Excel has a 29 Feb 1900 that never was)
        return None
    else:
        base = datetime.date(1899, 12, 30) if whole > 60 else datetime.date(1899, 12, 31)
    try:
        d = base + datetime.timedelta(days=whole)
    except OverflowError:
        return None
    return Day(d.year, d.month, d.day, " %02d:%02d:%02d" % (secs // 3600, secs % 3600 // 60, secs % 60) if secs else "")


REF = re.compile(r"\$?([A-Za-z]{1,3})\$?([0-9]{1,7})")


def ref(s):
    m = REF.fullmatch(s or "")
    if not m:
        return None
    c = 0
    for ch in m[1].upper():
        c = c * 26 + ord(ch) - 64
    r = int(m[2])
    return (r, c) if 1 <= r <= 1_048_576 and c <= 16_384 else None


def nothing(*a):
    pass


def raise_it(text):
    """what follows stands higher or lower than the rest: the 1 of a note after 1200 makes no 12001, and 10 with a raised 6 no 106"""
    if text and text[-1][-1:].isdigit():
        text.append("^")


class Sheet:
    """one sheet while it is read"""

    def __init__(self, book, source, shared, xfs, old):
        self.book, self.source, self.shared, self.xfs, self.old = book, source, shared, xfs, old
        self.grid, self.merged, self.errors = {}, [], Counter()
        self.row = self.col = self.phonetic = self.unsolved = self.shares = 0
        self.hidden, self.filter = set(), False
        # the program that wrote the formulas has worked out none of them and put a 0 for each: it says so in the workbook
        self.later = False
        self.at, self.kind, self.look, self.text, self.formula, self.take = None, "n", "", [], False, False
        self.raised = False

    def start(self, tag, a):
        if tag == "c":
            at = ref(a.get("r")) or (self.row, self.col + 1)
            self.at, self.col = at, at[1]
            self.kind, self.look, self.text, self.formula = a.get("t", "n"), a.get("s", ""), [], False
        elif tag == "v" or tag == "t":
            self.take = self.at is not None
            if self.raised:
                raise_it(self.text)
        elif tag == "r":
            self.raised = False
        elif tag == "vertAlign":
            self.raised = a.get("val") in ("superscript", "subscript")
        elif tag == "row":
            r = a.get("r", "")
            self.row = int(r) if r.isdigit() and 0 < int(r) <= 1_048_576 else self.row + 1
            self.col = 0
            if a.get("hidden") in ("1", "true"):
                self.hidden.add(self.row)
        elif tag == "filterColumn":
            self.filter = True
        elif tag == "f":
            self.formula = True
        elif tag == "rPh":
            self.phonetic += 1
        elif tag == "mergeCell" and len(self.merged) < 100_000:
            x, _, y = a.get("ref", "").partition(":")
            if ref(x) and ref(y):
                self.merged.append((ref(x), ref(y)))

    def data(self, s):
        if self.take and not self.phonetic:
            self.text.append(s)

    def end(self, tag):
        if tag == "v" or tag == "t":
            self.take = self.raised = False
        elif tag == "rPh":
            self.phonetic -= 1
        elif tag == "c" and self.at:
            s, at = "".join(self.text), self.at
            self.at = None
            if not s or self.later and self.formula and s.strip() == "0":
                self.unsolved += self.formula
                return
            self.book[0] += 1
            if self.book[0] > CELLS_MOST:
                raise Told("%s has more than %d cells. That is too much to read at once." % (self.source, CELLS_MOST))
            v = self.value(s)
            if v is not None:
                self.grid.setdefault(at[0], {})[at[1]] = v

    def value(self, s):
        k = self.kind
        if k == "s":
            return self.shared[int(s)] if s.isdigit() and int(s) < len(self.shared) else None
        if k in ("str", "inlineStr", "d"):
            return s[:FIELD_MOST]
        if k == "b":
            return s.strip() == "1"
        if k == "e":
            self.errors[short(s, 10)] += 1
            return None
        try:
            d = Decimal(s.strip())
            if not d.is_finite() or abs(d.adjusted()) > 300:
                return s
        except ArithmeticError:
            return s
        if len(d.as_tuple().digits) > 15:
            # (Excel itself knows 15 digits; the file holds 0.30000000000000004)
            with localcontext() as x:
                x.prec = 15
                d = +d
        v = int(d) if d == d.to_integral_value() else d.normalize()
        how = self.xfs[int(self.look)] if self.look.isdigit() and int(self.look) < len(self.xfs) else ""
        if how == "date":
            return excel_day(v, self.old) or v
        if how == "time" and 0 <= v < 5000:
            # (a time of the day, or a duration of more than one)
            sec = int((Decimal(v) * 86400).to_integral_value(rounding=ROUND_HALF_UP))
            return "%02d:%02d:%02d" % (sec // 3600, sec % 3600 // 60, sec % 60) if sec < 9999 * 3600 else v
        if how == "percent":
            self.shares += 1
        elif how[:6] == "zeros:" and isinstance(v, int) and v >= 0:
            return str(v).zfill(int(how[6:]))
        return v


def read_xlsx(path, source, stem, taken):
    z = Zip(path, source)
    if "content.xml" in z.names:
        raise Told("%s is an OpenDocument file. This tool reads CSV, Excel (.xlsx) and SQLite." % source)
    if any(n.endswith("workbook.bin") for n in z.names):
        raise Told("%s is a binary workbook (.xlsb). Saved as .xlsx it can be read." % source)
    if "xl/workbook.xml" not in z.names:
        raise Told("%s is no Excel file." % source)
    sheets, rels, old, later = [], {}, [False], [False]

    def book(tag, a):
        if tag == "sheet":
            sheets.append((a.get("name", "Sheet"), next((v for k, v in a.items() if k.rsplit(":", 1)[-1] == "id"), ""), a.get("state", "visible")))
        elif tag == "workbookPr":
            old[0] = a.get("date1904", "0").lower() in ("1", "true")
        elif tag == "calcPr":
            later[0] = a.get("fullCalcOnLoad", "0").lower() in ("1", "true")

    def rel(tag, a):
        if tag == "Relationship":
            rels[a.get("Id")] = a.get("Target", "")

    z.parse("xl/workbook.xml", book, nothing, nothing)
    z.parse("xl/_rels/workbook.xml.rels", rel, nothing, nothing)
    # the texts all sheets share
    shared, cur, on = [], [], [False, 0, False]

    def s1(tag, a):
        if tag == "si":
            cur.clear()
        elif tag == "rPh":
            on[1] += 1
        elif tag == "r":
            on[2] = False
        elif tag == "vertAlign":
            on[2] = a.get("val") in ("superscript", "subscript")
        elif tag == "t":
            on[0] = True
            if on[2]:
                raise_it(cur)

    def s2(tag):
        if tag == "si":
            shared.append("".join(cur)[:FIELD_MOST])
            if len(shared) > CELLS_MOST:
                raise Told("%s holds more texts than can be read at once." % source)
        elif tag == "rPh":
            on[1] -= 1
        elif tag == "t":
            on[0] = on[2] = False

    def s3(s):
        if on[0] and not on[1]:
            cur.append(s)

    z.parse("xl/sharedStrings.xml", s1, s2, s3)
    # how numbers are shown: dates are numbers with a format
    formats, xfs, inside = {}, [], [False]

    def f1(tag, a):
        if tag == "numFmt":
            formats[a.get("numFmtId")] = format_kind(a.get("formatCode", ""))
        elif tag == "cellXfs":
            inside[0] = True
        elif tag == "xf" and inside[0]:
            i = a.get("numFmtId", "0")
            no = int(i) if i.isdigit() else 0
            xfs.append(formats[i] if i in formats else "date" if no in DATE_IDS else "time" if no in TIME_IDS else "percent" if no in (9, 10) else "")

    def f2(tag):
        if tag == "cellXfs":
            inside[0] = False

    z.parse("xl/styles.xml", f1, f2, nothing)
    rest, sheets = sheets[SHEETS_MOST:], sheets[:SHEETS_MOST]
    out, count = [], [0]
    for title, rid, state in sheets:
        parts = []
        target = rels.get(rid, "").replace("\\", "/")
        for p in (target if target.startswith("/") else "xl/" + target).split("/"):
            if p == "..":
                parts = parts[:-1]
            elif p not in ("", "."):
                parts.append(p)
        s = Sheet(count, source, shared, xfs, old[0])
        s.later = later[0]
        if not z.parse("/".join(parts), s.start, s.end, s.data):
            continue
        # a name that stands over several merged rows belongs to all of them. A number may be meant once (a budget for three people) or
        # for each (a year): it stays in the first row, and that is told
        filled, once = 0, []
        for (r1, c1), (r2, c2) in s.merged:
            v = s.grid.get(r1, {}).get(c1)
            if v is None or c1 != c2 or r1 == r2:
                continue
            if isinstance(v, (int, Decimal)) or isinstance(v, str) and look(v.strip())[0] in ("num", "amb", "clock"):
                once.append("%s in rows %d to %d" % (short(plain_text(v), 20), r1, r2))
            elif r2 - r1 < 100_000:
                for r in range(r1 + 1, r2 + 1):
                    if r in s.grid and c1 not in s.grid[r]:
                        s.grid[r][c1] = v
                        filled += 1
        where = "sheet %s of %s" % (short(title, 40), source)
        own = len(sheets) > 1 or not re.fullmatch(r"(Sheet|Tabelle|Table|Feuil|Hoja)\s?\d*", title)
        parts = []
        if s.grid:
            cols = sorted({c for r in s.grid.values() for c in r})
            nums = sorted(s.grid)
            if len(cols) * len(nums) > CELLS_MOST * 8:
                raise Told("%s: its cells lie too far apart to be a table." % where)
            grid = [[s.grid[r].get(c) for c in cols] for r in nums]
            begin = tables_in(grid, nums, True)
            parts = [build(table_name(title if own else stem, taken), where, grid[a:b], nums[a:b], "") for a, b in zip(begin, begin[1:] + [len(nums)])]
            parts = [t for t in parts if t is not None]
        if not parts:
            if not s.unsolved:
                continue
            parts = [Table(table_name(title, taken), where)]
        below_each_other(parts, where)
        for t in parts:
            away = [int(r in s.hidden) for r in t.rows]
            if any(away):
                n = one_of_its_own("hidden_in_excel", {c[0].lower() for c in t.cols})
                t.cols.append((n, "integer", away))
                t.colnotes[n] = []
                t.warn.append("%s: %s hidden in Excel%s and counted here all the same. To leave them out: WHERE %s = 0." % (quoted(t.name), plural(sum(away), "row is", "rows are"), " by a filter" if s.filter else "", quoted(n)))
        # (what was seen in the sheet as a whole is said of each table in it)
        t = Table(parts[0].name, where)
        q = quoted(t.name) if len(parts) == 1 else "the sheet with " + quoted(t.name)
        if state != "visible":
            t.notes.append("this sheet is hidden in Excel.")
        if filled:
            t.notes.append("%s below a merged cell got its value." % plural(filled, "empty cell", "empty cells"))
        if once:
            t.warn.append("%s: a number in a merged cell stands in the first of its rows only and is empty in the others (%s): it may be meant for all of them together or for each." % (q, "; ".join(once[:4]) + ("; and %d more" % (len(once) - 4) if len(once) > 4 else "")))
        if s.shares:
            t.warn.append("%s: percentages are shares here (0.125 is 12.5%%)." % q)
        if s.errors:
            t.warn.append("%s: %s an error of Excel (%s) and count%s as empty." % (q, plural(sum(s.errors.values()), "cell holds", "cells hold"), ", ".join(e for e, _ in s.errors.most_common(3)), "s" if sum(s.errors.values()) == 1 else ""))
        if s.unsolved:
            t.warn.append("%s: %s no result in the file and count%s as empty. Opened and saved in Excel once, they have one." % (q, plural(s.unsolved, "formula has", "formulas have"), "s" if s.unsolved == 1 else ""))
        for p in parts:
            p.notes += t.notes
            p.warn += t.warn
        out += parts
    if not out:
        raise Told("%s holds no table: its sheets are empty." % source)
    if rest:
        out[0].notes.append("%d more sheets were not read." % len(rest))
    return out


# ---------------------------------------------------------------- numbers in answers

EXACT = {}
LEFT = []       # texts that were left out of a sum


def as_decimal(x):
    """a number without the dust of binary fractions"""
    if isinstance(x, Decimal):
        return x
    return Decimal(x) if isinstance(x, int) else Decimal(format(x, ".15g"))


def show_number(x):
    if isinstance(x, int):
        return str(int(x))
    if isinstance(x, float):
        if x in EXACT:
            return EXACT[x]
        if x != x or x in (float("inf"), float("-inf")):
            return str(x)
    d = as_decimal(x)
    if d == 0:
        return "0"
    if -8 <= d.adjusted() <= 20:
        s = format(d, "f")
        return s.rstrip("0").rstrip(".") if "." in s else s
    return format(d.normalize(), "E").replace("E+", "e+").replace("E-", "e-")


def to_float(d):
    """an exact number for SQLite, which knows only binary fractions; its digits are kept for the answer"""
    f = float(d)
    s = format(d, "f")
    if len(d.normalize().as_tuple().digits) > 15 and len(s) < 40:
        EXACT[f] = s.rstrip("0").rstrip(".") if "." in s else s
    return f


class guard:
    """an error in one of our functions reaches the model in words (SQLite only says that a function failed)"""
    said = None

    def __enter__(self):
        return self

    def __exit__(self, kind, e, tb):
        if isinstance(e, Told):
            guard.said = str(e)
        return False


class Sum:
    """sum in decimals. A text in it is read as a number only if it is one without doubt"""
    kind = "sum"

    def __init__(self):
        self.t = Decimal(0)
        self.n = 0
        self.real = False
        self.commas = self.unsure = 0

    def of(self, x, sign):
        if isinstance(x, float):
            if x != x or x in (float("inf"), float("-inf")):
                return None
            self.real = True
            return as_decimal(x)
        if isinstance(x, int):
            return Decimal(x)
        if not isinstance(x, str) or not x.strip():
            return None
        k = number(x)
        if k is None or (k[0] == "code" and not DIGITS.fullmatch(x.strip())):
            if sign > 0 and len(LEFT) < 100_000:
                LEFT.append((self.kind, x))
            return None
        if k[0] == "code":
            return Decimal(x.strip())
        v = k[2]
        if k[0] == "amb":
            self.unsure += sign
            v = k[2] if k[1] == "." else k[3]
        self.commas += sign * (k[1] == "C")
        if self.commas and self.unsure:
            raise Told("Some of these texts have a comma for decimals and some can be read either way (%s). num(column, ',') or num(column, '.') says which sign stands before the decimals." % short(x, 20))
        self.real |= isinstance(v, Decimal)
        return Decimal(v)

    def step(self, x):
        with guard():
            d = self.of(x, 1)
            if d is not None:
                with localcontext() as c:
                    c.prec = 60
                    self.add(d, 1)

    def inverse(self, x):
        with guard():
            d = self.of(x, -1)
            if d is not None:
                with localcontext() as c:
                    c.prec = 60
                    self.add(-d, -1)

    def add(self, d, n):
        self.t += d
        self.n += n

    def value(self):
        if not self.n:
            return None
        if not self.real and abs(self.t) < 2 ** 63:
            return int(self.t)
        return to_float(self.t)

    def finalize(self):
        return self.value()


class Avg(Sum):
    kind = "avg"

    def value(self):
        return float(self.t / self.n) if self.n else None


class Total(Sum):
    kind = "total"

    def value(self):
        return to_float(self.t)


class Median(Sum):
    kind = "median"

    def __init__(self):
        Sum.__init__(self)
        self.l = []

    def add(self, d, n):
        self.l.append(d)

    def finalize(self):
        l = sorted(self.l)
        k = len(l) // 2
        if not l:
            return None
        m = l[k] if len(l) % 2 else (l[k - 1] + l[k]) / 2
        return int(m) if not self.real and m == m.to_integral_value() else to_float(m)


class Stdev(Median):
    kind = "stdev"

    def finalize(self):
        if len(self.l) < 2:
            return None
        m = sum(self.l) / len(self.l)
        return float((sum((x - m) ** 2 for x in self.l) / (len(self.l) - 1)).sqrt())


def sql_round(x, n=0):
    if isinstance(x, str):
        k = number(x)
        x = k[2] if k and k[0] == "num" else None
    if x is None or isinstance(x, bytes) or n is None or x in (float("inf"), float("-inf")):
        return None
    n = max(0, min(int(n), 15))
    d = as_decimal(x)
    if d.adjusted() + n > 25:
        return float(d)
    with localcontext() as c:
        c.prec = 60
        return float(d.quantize(Decimal(1).scaleb(-n), rounding=ROUND_HALF_UP))


def sql_num(x, sep=None):
    """num(text, ',') or num(text, '.'): the number in a text, with the sign that stands before its decimals"""
    if x is None or isinstance(x, (int, float)):
        return x
    if not isinstance(x, str):
        return None
    with guard():
        if sep not in (None, ",", "."):
            raise Told("num(text, sign): the sign before the decimals is ',' or '.'")
        k = number(x)
        if k is None or k[0] == "code":
            s = x.strip()
            return int(s) if DIGITS.fullmatch(s) and len(s) < 19 else None
        v = k[2]
        if k[0] == "amb":
            if sep is None:
                raise Told("'%s' can be a decimal or a number with thousands. Say which sign stands before the decimals: num(column, ',') or num(column, '.')." % short(x, 20))
            v = k[2] if k[1] == sep else k[3]
        elif sep and k[1] in ("D", "C") and k[1] != ("D" if sep == "." else "C"):
            return None
        return v if isinstance(v, int) else float(v)


def part_of_day(at, n):
    def f(s):
        return int(s[at:at + n]) if isinstance(s, str) and YMD.match(s) and s[4] == s[7:8] == "-" else None
    return f


# ---------------------------------------------------------------- asking

ALLOWED = {sqlite3.SQLITE_SELECT, sqlite3.SQLITE_READ, sqlite3.SQLITE_FUNCTION, sqlite3.SQLITE_RECURSIVE}
NEVER = {"load_extension", "readfile", "writefile", "edit", "fts3_tokenizer", "fts5"}
CLOSED = ("pragma_", "sqlite_dbpage", "dbstat", "sqlite_stmt", "bytecode", "tables_used", "fsdir", "zipfile", "csv")
READ = set()


def authorize(action, a, b, db, inner):
    if action not in ALLOWED:
        return sqlite3.SQLITE_DENY
    if action == sqlite3.SQLITE_FUNCTION and (b or "").lower() in NEVER:
        return sqlite3.SQLITE_DENY
    if action == sqlite3.SQLITE_READ:
        if not db and (a or "").lower().startswith(CLOSED) or (a or "").lower().startswith("pragma_"):
            return sqlite3.SQLITE_DENY
        READ.add((a, b))
    return sqlite3.SQLITE_OK


def pieces(sql):
    """the SQL without its comments, where a / divides, and the texts in it"""
    out, texts, cuts, i, n, size = [], [], [], 0, len(sql), 0
    while i < n:
        c, two = sql[i], sql[i:i + 2]
        if two == "--" or two == "/*":
            j = sql.find("\n" if two == "--" else "*/", i + 2)
            i = n if j < 0 else j + (0 if two == "--" else 2)
            s = " "
        elif c in "'\"`[":
            e = "]" if c == "[" else c
            j = i + 1
            while j < n and not (sql[j] == e and (c == "[" or sql[j + 1:j + 2] != e)):
                j += 2 if sql[j] == e else 1
            s = sql[i:j + 1]
            if c == "'":
                texts.append(s[1:-1].replace("''", "'"))
            i = j + 1
        else:
            if c == "/":
                cuts.append(size)
            s = c
            i += 1
        out.append(s)
        size += len(s)
    s = "".join(out)
    lead = len(s) - len(s.lstrip())
    return s.strip().rstrip("; \t\r\n"), [c - lead for c in cuts], texts


def cell(x, most):
    if x is None:
        return "NULL"
    if isinstance(x, (int, float)):
        return show_number(x)
    if isinstance(x, bytes):
        return "(%d bytes)" % len(x)
    s = x[:most].replace("\r\n", "\n").replace("\r", "\n").replace("\n", "\\n").replace("|", "\\|")
    s = "".join(" " if ord(c) < 32 or 127 <= ord(c) < 160 or c in "\u2028\u2029" else c for c in s)
    return s if len(x) <= most else "%s\u2026 (%d letters)" % (s, len(x))


class Base:
    """an SQLite file: the name it is attached as, its file, its tables"""

    def __init__(self, name, source, tables):
        self.name, self.source, self.tables = name, source, tables


def connect(files, tmp, better=True):
    """all tables of all files in one database in memory; SQLite files are attached for reading"""
    con = sqlite3.connect("file::memory:", uri=True, isolation_level=None, timeout=3)
    for k in (sqlite3.SQLITE_DBCONFIG_DQS_DML, sqlite3.SQLITE_DBCONFIG_DQS_DDL, sqlite3.SQLITE_DBCONFIG_TRUSTED_SCHEMA, sqlite3.SQLITE_DBCONFIG_ENABLE_LOAD_EXTENSION):
        con.setconfig(k, False)
    functions(con, better)
    con.execute("PRAGMA temp_store=MEMORY")
    con.execute("PRAGMA cell_size_check=ON")
    con.text_factory = lambda b: b.decode("utf-8", "replace")
    tables, bases, taken = [], [], {"main", "temp"}
    for f in files:
        # ("open": the file that was looked at and allowed, whatever lies at its place by now)
        path, source = f["path"], short(f["name"], 120)
        seen = f.get("open") or path
        stem, _, end = re.split(r"[\\/]", source)[-1].rpartition(".")
        stem = stem or end
        with open(seen, "rb") as h:
            top = h.read(100)
        if not top:
            raise Told("%s is empty." % source)
        if top[:16] == b"SQLite format 3\0":
            # (such a database has files beside it, so it is opened by its place)
            if seen != path and not os.path.samefile(seen, path):
                raise Told("%s was moved or replaced just now." % source)
            bases.append(attach(con, path, source, table_name(stem, taken), top, tmp, len(bases)))
        elif top[:4] in (b"PK\3\4", b"PK\5\6"):
            tables += read_xlsx(seen, source, stem, taken)
        elif top[:8] == b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1":
            raise Told("%s is an old Excel file (.xls), or one with a password. Saved as .xlsx without one it can be read." % source)
        elif top[:5] == b"%PDF-":
            raise Told("%s is a PDF, not a table." % source)
        else:
            tables += read_csv(seen, source, table_name(stem, taken), end.lower() in ("tsv", "tab"), taken)
    kinds = {"integer": "INTEGER", "decimal": "REAL", "date": "TEXT", "text": "TEXT"}
    for t in tables:
        if not t.cols:
            continue
        # (rowid is the row in the file: that is how a model can name it to the user)
        con.execute("CREATE TABLE %s (%s)" % (id_(t.name), ", ".join("%s %s" % (id_(n), kinds[k]) for n, k, _ in t.cols)))
        con.execute("BEGIN")
        con.executemany("INSERT INTO %s (rowid,%s) VALUES (%s)" % (id_(t.name), ",".join(id_(n) for n, _, _ in t.cols), ",".join("?" * (len(t.cols) + 1))), zip(t.rows, *[c for _, _, c in t.cols]))
        con.execute("COMMIT")
        in_time()
    return con, tables, bases


# What another program has not written into its SQLite file yet lies beside it: in a -journal (what stood there before a change that
# did not end) or in a -wal (what is new). SQLite would work it in by itself, and that must not happen here: at the end of a journal
# can stand the name of another file, and SQLite deletes that file; and both can name a page so far out that the copy fills the disk.
# So both are worked into the copy here, byte by byte as SQLite does it, no name in them is ever used, and SQLite opens every file
# for reading only.
JOURNAL = bytes.fromhex("d9d505f920a163d7")
COPY_MOST = 600_000_000


def page_size(n):
    return 512 <= n <= 65536 and n & (n - 1) == 0


def too_far(source):
    return Told("%s: what lies beside it speaks of a file of another size. It is damaged, or does not belong to it." % source)


def roll_back(db, side, source):
    """db: the copy, side: its -journal. What was there before the change that did not end comes back"""
    size = side.seek(0, 2)
    side.seek(0)
    head = side.read(28)
    # (SQLite looks at none that is shorter than a sector)
    if size < 512 or head[:8] != JOURNAL:
        return
    side.seek(-8, 2)
    if side.read(8) == JOURNAL:
        raise Told("%s belongs to an unfinished change over several files at once, and only the program that made it can finish or undo that. Open it there once and close it, or save a copy from there." % source)
    pages, sector, page = struct.unpack(">3I", head[16:28])
    db.seek(16)
    own_size = int.from_bytes(db.read(2), "big")
    page = page or (65536 if own_size == 1 else own_size)
    if not page_size(page) or not (32 <= sector <= 65536 and sector & (sector - 1) == 0):
        return
    if pages * page > COPY_MOST:
        raise too_far(source)
    db.truncate(pages * page)
    at = 0
    while at + sector <= size:
        side.seek(at)
        head = side.read(20)
        if head[:8] != JOURNAL:
            return
        count, seed = struct.unpack(">2I", head[8:16])
        at += sector
        side.seek(at)
        for _ in range((size - sector) // (page + 8) if count == 0xFFFFFFFF else count):
            one = side.read(page + 8)
            if len(one) < page + 8:
                return
            in_time()
            at += page + 8
            no, data = int.from_bytes(one[:4], "big"), one[4:4 + page]
            if no == 0 or no == 0x40000000 // page + 1:
                return
            if no > pages:
                continue
            if (seed + sum(data[page - 200:0:-200])) & 0xFFFFFFFF != int.from_bytes(one[-4:], "big"):
                return
            db.seek((no - 1) * page)
            db.write(data)
        at = -(-at // sector) * sector


def added(order, data, a, b):
    """the checksum of a -wal, carried on from a and b"""
    w = iter(struct.unpack("%s%dI" % (order, len(data) // 4), data))
    for x, y in zip(w, w):
        a = (a + x + b) & 0xFFFFFFFF
        b = (b + y + a) & 0xFFFFFFFF
    return a, b


def take_in(db, side, source):
    """db: the copy, side: its -wal. Every change in it that was ended is worked in"""
    head = side.read(32)
    if len(head) < 32:
        return
    magic, version, page = struct.unpack(">3I", head[:12])
    order = ">" if magic & 1 else "<"
    if magic & ~1 != 0x377F0682 or not page_size(page):
        return
    a, b = added(order, head[:24], 0, 0)
    if struct.pack(">2I", a, b) != head[24:]:
        return
    if version != 3007000:
        raise Told("%s was written by a newer SQLite than this one can read." % source)
    done, new, pages, at = {}, {}, 0, 32
    while True:
        one = side.read(24 + page)
        no, end = struct.unpack(">2I", one[:8]) if len(one) == 24 + page else (0, 0)
        if no == 0 or one[8:16] != head[16:24]:
            break
        in_time()
        a, b = added(order, one[24:], *added(order, one[:8], a, b))
        if struct.pack(">2I", a, b) != one[16:24]:
            break
        new[no] = at + 24
        at += 24 + page
        if end:
            done.update(new)
            new, pages = {}, end
    if not pages:
        return
    if pages * page > COPY_MOST:
        raise too_far(source)
    if 1 in done:
        side.seek(done[1] + 16)
        own_size = int.from_bytes(side.read(2), "big")
    else:
        db.seek(16)
        own_size = int.from_bytes(db.read(2), "big")
    if (65536 if own_size == 1 else own_size) != page:
        raise too_far(source)
    db.truncate(pages * page)
    for no, where in done.items():
        if no <= pages:
            side.seek(where)
            db.seek((no - 1) * page)
            db.write(side.read(page))


def begins(path):
    with open(path, "rb") as f:
        return f.read(32)


def copied(path, side, source, tmp, k):
    """a copy of a SQLite file with what lies beside it worked in. The owner's folder is only read"""
    if os.path.getsize(path) + sum(os.path.getsize(path + e) for e in side) > COPY_MOST:
        raise Told("%s is in use by another program and too large to copy. Close that program first." % source)
    os.makedirs(tmp, exist_ok=True)
    new = os.path.join(tmp, "copy%d" % k)
    for _ in range(3):
        for e in [""] + side:
            shutil.copyfile(path + e, new + e.replace("-", "."))
        # (was it written to meanwhile? Then the parts do not belong together)
        if filecmp.cmp(path, new, shallow=False) and all(os.path.exists(path + e) and begins(path + e) == begins(new + e.replace("-", ".")) for e in side):
            break
        in_time()
    else:
        raise Told("%s is being written to by another program right now. Ask again in a moment, or close that program." % source)
    with open(new, "r+b") as db:
        for e, work in (("-journal", roll_back), ("-wal", take_in)):
            if e in side:
                with open(new + e.replace("-", "."), "rb") as f:
                    work(db, f, source)
    return new


def attach(con, path, source, name, top, tmp, k):
    side = [e for e in ("-journal", "-wal") if os.path.exists(path + e) and os.path.getsize(path + e) > 0]
    if any(os.path.islink(path + e) for e in side):
        raise Told("%s: what lies beside it is a link to somewhere else. It is not followed." % source)
    # (immutable: SQLite looks for nothing beside the file and makes nothing there, as it would for one that is written with a -wal)
    mode = "?mode=ro&immutable=1" if side or top[18] == 2 or top[19] == 2 else "?mode=ro"
    if side:
        path = copied(path, side, source, tmp, k)
    p = path[4:] if path.startswith("\\\\?\\") else path
    try:
        con.execute("ATTACH ? AS %s" % id_(name), ("file:///" + quote(p.replace("\\", "/"), safe="/:") + mode,))
        l = con.execute("SELECT name, type FROM %s.sqlite_schema WHERE type IN ('table','view') AND name NOT LIKE 'sqlite!_%%' ESCAPE '!' ORDER BY name" % id_(name)).fetchall()
    except sqlite3.Error as e:
        own(e)
        raise Told("%s could not be opened: %s." % (source, short(e, 100)))
    return Base(name, source, l)


def id_(s):
    return '"%s"' % s.replace('"', '""')


# SQLite's functions that are done better here. Where a file's own view uses one of them they are left as they are: a file is not
# trusted, so nothing that is made here can be called from inside its views, generated columns and defaults (trusted_schema)
BETTER = {"sum", "avg", "total", "round", "lower", "upper", "like"}


class Again(Exception):
    """a view or column of the file uses one of BETTER: once more with SQLite's own"""


def own(e):
    m = re.search(r"unsafe use of (\w+)\(\)", str(e))
    if m and m[1].lower() in BETTER:
        raise Again()


@lru_cache(200)
def like_parts(pattern, esc):
    """what stands between the % of a pattern: how long each piece is, and what finds it"""
    out, cur, it = [], [], iter(pattern)
    for c in it:
        if c == esc:
            c = next(it, None)
            if c is None:
                return []
            cur.append(re.escape(c.lower()))
        elif c == "%":
            out.append(cur)
            cur = []
        else:
            cur.append("." if c == "_" else re.escape(c.lower()))
    return [(len(x), re.compile("".join(x), re.S)) for x in out + [cur]]


def sql_like(pattern, value, *esc):
    """LIKE. SQLite's own takes small and capital letters for the same only from a to z, so "%\u00e4rger%" would not find "\u00c4rger\""""
    if pattern is None or value is None or None in esc:
        return None
    if isinstance(value, bytes) or isinstance(pattern, bytes):
        return 0
    l, s = like_parts(str(pattern), esc[0] if esc else None), str(value).lower()
    if not l:
        return 0
    if len(l) == 1:
        return int(l[0][1].fullmatch(s) is not None)
    m = l[0][1].match(s)
    for n, r in l[1:-1]:
        m = m and r.search(s, m.end())
    n, r = l[-1]
    return int(m is not None and len(s) - n >= m.end() and r.fullmatch(s, len(s) - n) is not None)


def functions(con, better):
    """before any file is attached: SQLite refuses a function inside a file's own schema only if it knew it when it read that schema"""
    con.execute("PRAGMA trusted_schema=OFF")
    if better:
        for n, c in (("sum", Sum), ("avg", Avg), ("total", Total)):
            con.create_window_function(n, 1, c)
        for n, args, f in (("round", 1, sql_round), ("round", 2, sql_round), ("lower", 1, lambda s: s.lower() if isinstance(s, str) else s), ("upper", 1, lambda s: s.upper() if isinstance(s, str) else s), ("like", 2, sql_like), ("like", 3, sql_like)):
            con.create_function(n, args, f, deterministic=True)
    con.create_aggregate("median", 1, Median)
    con.create_aggregate("stdev", 1, Stdev)
    for n, args, f in (("num", 1, sql_num), ("num", 2, sql_num), ("year", 1, part_of_day(0, 4)), ("month", 1, part_of_day(5, 2)), ("day", 1, part_of_day(8, 2))):
        con.create_function(n, args, f, deterministic=True)


def lock(con):
    con.execute("PRAGMA query_only=ON")
    con.setconfig(sqlite3.SQLITE_DBCONFIG_DEFENSIVE, True)
    con.setconfig(sqlite3.SQLITE_DBCONFIG_ENABLE_TRIGGER, False)
    for k, v in ((sqlite3.SQLITE_LIMIT_ATTACHED, 0), (sqlite3.SQLITE_LIMIT_LENGTH, 30_000_000), (sqlite3.SQLITE_LIMIT_SQL_LENGTH, 100_000), (sqlite3.SQLITE_LIMIT_EXPR_DEPTH, 400), (sqlite3.SQLITE_LIMIT_COMPOUND_SELECT, 200), (sqlite3.SQLITE_LIMIT_LIKE_PATTERN_LENGTH, 1000)):
        con.setlimit(k, v)
    con.set_authorizer(authorize)
    con.set_progress_handler(lambda: 1 if time.monotonic() > END[0] else 0, 20_000)


def places(tables, bases):
    """every table and view: (as it is written in a query, its own name, its columns or None)"""
    far = len(bases) > 1 or (tables and bases)
    return [(quoted(t.name), t.name, None) for t in tables if t.cols] + [((quoted(b.name) + "." if far else "") + quoted(n), n, b) for b in bases for n, _ in b.tables]


def schema(con, tables, bases):
    """the names there are, for a query that named another"""
    l = []
    for q, _, _ in places(tables, bases)[:40]:
        try:
            l.append("%s(%s)" % (q, ", ".join(quoted(d[0]) for d in con.execute("SELECT * FROM %s LIMIT 0" % q).description)))
        except sqlite3.Error:
            l.append(q)
    s = "; ".join(l)
    return s if len(s) < 1500 else s[:1500] + "\u2026"


def run(con, clean, tables, bases):
    """start the query. A file with one table: whatever the query calls it, that one is meant"""
    try:
        return con.execute(clean), None
    except sqlite3.OperationalError as e:
        m = re.fullmatch(r"no such table: (.+)", str(e))
        l = places(tables, bases)
        if not m or len(l) != 1 or "." in m[1] and not m[1].lower().endswith((".csv", ".xlsx", ".tsv", ".db", ".sqlite")):
            raise
        con.set_authorizer(None)
        con.execute("PRAGMA query_only=OFF")
        try:
            con.execute("CREATE TEMP VIEW %s AS SELECT * FROM %s" % (id_(m[1]), l[0][0]))
        finally:
            con.execute("PRAGMA query_only=ON")
            con.set_authorizer(authorize)
        return con.execute(clean), "The table is called %s." % l[0][0]


def ask(con, sql, tables, bases, room, better=True):
    clean, cuts, texts = pieces(sql)
    if not re.match(r"(select|with|values)\b", clean, re.I):
        raise Told("Only a question can be asked here: one SELECT, or WITH ... SELECT. Nothing can be changed.")
    guard.said = None
    READ.clear()
    try:
        cur, called = run(con, clean, tables, bases)
    except (sqlite3.Error, sqlite3.Warning) as e:
        raise Told(explain(e, con, tables, bases))
    read = set(READ)
    names = [d[0] for d in cur.description or []]
    most = max(120, room // 2) if len(names) == 1 else 160 if len(names) < 12 else 60
    top = " | ".join(cell(n, 60) for n in names)
    out, used, n, full, rows, late = [], len(top), 0, False, [], False
    budget = room * 3 // 4 - 100
    try:
        for r in cur:
            n += 1
            if len(rows) < 200:
                rows.append(r)
            if not full:
                l = " | ".join(cell(x, most) for x in r)
                if used + len(l) + 1 > budget and out:
                    full = True
                else:
                    out.append(l)
                    used += len(l) + 1
    except (sqlite3.Error, sqlite3.Warning, OverflowError) as e:
        if time.monotonic() <= END[0] or not out:
            raise Told(explain(e, con, tables, bases))
        late = True
    if late:
        head = "Stopped when the time was up, after %d rows; there are more. The first %d:" % (n, len(out))
    elif len(out) < n:
        head = "%d rows, the first %d:" % (n, len(out))
    else:
        head = "No rows." if n == 0 else "1 row:" if n == 1 else "%d rows:" % n
    text = head if n == 0 else "%s\n%s\n%s" % (head, top, "\n".join(out))
    notes = [called] if called else []
    if not better:
        notes.append("A view or column of this file calculates by itself: that is SQLite's own arithmetic, right to about 15 digits, and its lower and upper know only a to z.")
    if len(out) < n:
        notes.append("For the others use LIMIT and OFFSET, or let the query add up what you need.")
    if LEFT:
        what = Counter(x for _, x in LEFT)
        notes.append("%s left out of %s: %s." % (plural(len(LEFT), "text that is no number was", "texts that are no numbers were"), LEFT[0][0], ", ".join("'%s' (%d)" % (short(x, 20), c) for x, c in what.most_common(4))))
    notes += about(read, tables)
    notes += near(con, texts, read, n, rows, tables)
    if cuts and not late:
        notes += whole_division(con, clean, cuts, rows, budget)
    # (what does not fit is not left out without a word: the sum above may be the wrong one)
    more = "\nNote: There is more to look out for here than fits: ask without sql to see it."
    left = room - len(text) - len(more)
    kept = [x for x in notes if len(x) + 7 <= left and (left := left - len(x) - 7) >= 0]
    return text + "".join("\nNote: " + x for x in kept) + (more if len(kept) < len(notes) else "")


def explain(e, con, tables, bases):
    own(e)
    s = str(e)
    if guard.said:
        return guard.said
    if time.monotonic() > END[0] or "interrupted" in s:
        return "This query took too long and was stopped. Ask for less: a condition for every join, no endless recursion."
    if "one statement" in s:
        return "Only one SELECT at a time."
    if "authorized" in s or "prohibited" in s:
        return "Only reading is possible here: SELECT over the tables of the files you named (%s)." % short(s, 80)
    if "too big" in s:
        return "The answer would hold a text of more than 30 million letters. Ask for less."
    if "no such column" in s or "no such table" in s or "ambiguous" in s:
        hint = " A text needs single quotes: 'text'." if "no such column: \"" in s or "single-quotes" in s else ""
        return "%s.%s There are: %s" % (s.split(" - ")[0], hint, schema(con, tables, bases))
    if "no such function" in s:
        return "%s. There are SQLite's own functions, and median, stdev, year, month, day and num." % s
    return "SQLite says: %s." % s


def about(read, tables):
    """what is to be known about the columns and tables a query used"""
    out = []
    for t in tables:
        used = {(c or "").lower() for a, c in read if (a or "").lower() == t.name.lower()}
        if used:
            out += t.warn
            out += [x for c, notes in t.colnotes.items() if c.lower() in used for x in notes]
    return list(dict.fromkeys(out))


def near(con, texts, read, n, rows, tables):
    """nothing came back: is a text of the query only written differently in the table?"""
    if n > 1 or (n == 1 and any(x not in (None, 0) for x in rows[0])):
        return []
    out = []
    kinds = {(t.name, c): k for t in tables for c, k, _ in t.cols}
    for x in list(dict.fromkeys(texts))[:4]:
        w = x.strip("%").strip()
        if not w or "%" in w:
            continue
        for a, c in sorted((a, c) for a, c in read if a and c)[:12]:
            if kinds.get((a, c), "text") != "text":
                continue
            try:
                l = con.execute("SELECT %s, count(*), max(%s = ?) FROM %s WHERE lower(trim(%s)) = lower(?) GROUP BY 1 LIMIT 3" % (id_(c), id_(c), id_(a), id_(c)), (x, w)).fetchall()
            except sqlite3.Error:
                continue
            if l and not any(r[2] for r in l):
                out.append("There is no '%s' in %s, but %s." % (short(x, 30), quoted(c), " and ".join("'%s' (%s)" % (short(r[0], 30), plural(r[1], "row", "rows")) for r in l)))
    return out


def whole_division(con, clean, cuts, rows, budget):
    """7/2 is 3 in SQL. Where that changes the answer, both are given"""
    s = clean
    for c in reversed(cuts):
        if s[c:c + 1] == "/":
            s = s[:c] + "*1.0/" + s[c + 1:]
    try:
        other = [r for _, r in zip(range(200), con.execute(s))]
    except (sqlite3.Error, sqlite3.Warning, OverflowError):
        return []
    if [[cell(x, 40) for x in r] for r in rows] == [[cell(x, 40) for x in r] for r in other]:
        return []
    l = "; ".join(" | ".join(cell(x, 40) for x in r) for r in other[:3])
    return ["/ between whole numbers drops the rest in SQL (7/2 is 3). Divided exactly, %s: %s" % ("this is" if len(other) == 1 else "the first rows are", l[: max(200, budget // 2)])]


def overview(con, tables, bases, room):
    many = sum(1 for t in tables) + sum(len(b.tables) for b in bases)
    if not many:
        return "There is no table in it."
    each = max(300, (room - 100) // min(many, 12))
    out = []
    for t in tables:
        l = ["Table %s (%s): %s. rowid is the row in the file." % (quoted(t.name), t.source, plural(len(t.rows), "row", "rows"))]
        if t.cols:
            l.append(names_line([(n, t.about.get(n, "as written" if n.endswith("_text") else k)) for n, k, _ in t.cols], each * 6 // 10))
        odd = [x[:1].upper() + x[1:] for x in t.notes] + t.warn
        for n, _, _ in t.cols:
            if n in t.about:
                odd += [x for x in t.colnotes[n] if " in the file." not in x and "is text (" not in x and "; add up " not in x]
        gaps = [(n, sum(c is None for c in cs)) for n, _, cs in t.cols if n in t.about]
        gaps = ["%s %d" % (quoted(n), g) for n, g in gaps if 0 < g < len(t.rows)]
        if gaps:
            odd.append("Empty cells: %s." % (", ".join(gaps[:12]) + (" and in %d more columns" % (len(gaps) - 12) if len(gaps) > 12 else "")))
        if odd:
            l.append("Look out: " + " ".join(odd))
        out.append("\n".join(l + first_rows(con, id_(t.name), each)))
    names = {(b, n): q for q, n, b in places(tables, bases)}
    for b in bases:
        out.append("SQLite file %s: %s." % (b.source, plural(len(b.tables), "table or view", "tables and views")))
        for n, kind in b.tables:
            q = names[(b, n)]
            try:
                cols = [c[0] for c in con.execute("SELECT * FROM %s LIMIT 0" % q).description]
                size = con.execute("SELECT count(*) FROM %s" % q).fetchone()[0]
            except sqlite3.Error as e:
                out.append("%s %s could not be read: %s." % (kind.capitalize(), q, short(e, 80)))
                continue
            kinds, odd = [], []
            for c in cols[:200]:
                # (SQLite takes any value in any column: what is really there counts)
                try:
                    k = dict(con.execute("SELECT typeof(%s), count(*) FROM (SELECT %s FROM %s LIMIT 200000) GROUP BY 1" % (id_(c), id_(c), q)).fetchall())
                except sqlite3.Error:
                    k = {}
                k.pop("null", None)
                k = {{"real": "decimal", "blob": "bytes"}.get(a, a): v for a, v in k.items()}
                kinds.append((c, "decimal" if set(k) == {"integer", "decimal"} else max(k, key=k.get) if k else "empty"))
                if len(k) > 1 and set(k) != {"integer", "decimal"}:
                    odd.append("%s holds %s." % (quoted(c), " and ".join("%d %s" % (v, a) for a, v in k.items())))
            l = ["%s %s: %s." % (kind.capitalize(), q, plural(size, "row", "rows")), names_line(kinds, each * 6 // 10)]
            if odd:
                l.append("Look out: " + " ".join(odd[:6]))
            out.append("\n".join(l + first_rows(con, q, each)))
    s = "\n\n".join(out)
    if len(s) > room:
        s = s[: room - 80].rsplit("\n", 1)[0] + "\n\u2026 There is more. Ask with SQL, or for one file at a time."
    return s


def names_line(cols, room):
    l, used = [], 0
    for i, (n, k) in enumerate(cols):
        x = "%s (%s)" % (quoted(n), k)
        if used + len(x) > room and i:
            s = ", ".join(quoted(c) for c, _ in cols[i:])
            l.append("and %d more: %s" % (len(cols) - i, s if len(s) < room else s[:room] + "\u2026"))
            break
        l.append(x)
        used += len(x) + 2
    return "Columns: " + ", ".join(l)


def first_rows(con, table, room):
    try:
        rows = con.execute("SELECT * FROM %s LIMIT 3" % table).fetchall()
    except sqlite3.Error:
        return []
    if not rows:
        return []
    most = max(12, min(60, room // 3 // max(1, len(rows[0]))))
    return ["First rows:"] + [" | ".join(cell(x, most) for x in r)[: max(200, room // 3)] for r in rows]


def main(job):
    END[0] = time.monotonic() + job["secs"]
    con = None
    try:
        sql = job["sql"].strip()
        if sys.version_info < (3, 12):
            raise Told("Tables need Python 3.12 or newer, and the Python on this PC is %d.%d." % sys.version_info[:2])
        # (the overview adds nothing up)
        for better in (True, False) if sql else (False,):
            try:
                con, tables, bases = connect(job["files"], job["tmp"], better)
                lock(con)
                text = ask(con, sql, tables, bases, job["room"], better) if sql else overview(con, tables, bases, job["room"])
                break
            except Again:
                if con is not None:
                    con.close()
        return {"ok": True, "text": text}
    except Told as e:
        return {"ok": False, "text": str(e)}
    except MemoryError:
        return {"ok": False, "text": "This needs more memory than a tool may use. Ask for less, or split the file."}
    except (OSError, sqlite3.Error) as e:
        return {"ok": False, "text": "The file could not be read: %s." % short(e, 150)}
    finally:
        if con is not None:
            con.close()


if __name__ == "__main__":
    _out = main(json.loads(sys.stdin.buffer.read().decode("utf-8")))
    sys.stdout.buffer.write(json.dumps(_out, ensure_ascii=False).encode("utf-8", "replace"))
    sys.stdout.buffer.flush()
