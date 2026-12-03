// Minimal QR code encoder (byte mode, error correction M, versions 1-6, mask 0), enough for the
// short "lumen://tv?..." pairing link shown on the sign-in screen. ES5.
// qrMatrix(text) -> array of rows of booleans (true = dark), or null if the text is too long.
var qrMatrix = (function () {
    "use strict";
    // per version (M): [total codewords, ec codewords per block, blocks]; alignment centres
    var SPEC = [null, [26, 10, 1], [44, 16, 1], [70, 26, 1], [100, 18, 2], [134, 24, 2], [172, 16, 4]];
    var ALIGN = [null, [], [6, 18], [6, 22], [6, 26], [6, 30], [6, 34]];

    function gfMul(x, y) {
        var z = 0;
        for (var i = 7; i >= 0; i--) {
            z = (z << 1) ^ ((z >>> 7) * 0x11D);
            z ^= ((y >>> i) & 1) * x;
        }
        return z & 0xFF;
    }
    function rsDivisor(degree) {
        var r = [];
        for (var i = 0; i < degree - 1; i++) r.push(0);
        r.push(1);
        var root = 1;
        for (i = 0; i < degree; i++) {
            for (var j = 0; j < r.length; j++) {
                r[j] = gfMul(r[j], root);
                if (j + 1 < r.length) r[j] ^= r[j + 1];
            }
            root = gfMul(root, 0x02);
        }
        return r;
    }
    function rsRemainder(data, div) {
        var r = div.map(function () { return 0; });
        data.forEach(function (b) {
            var f = b ^ r.shift();
            r.push(0);
            for (var i = 0; i < r.length; i++) r[i] ^= gfMul(div[i], f);
        });
        return r;
    }
    function utf8(s) {
        var out = [], e = unescape(encodeURIComponent(s));
        for (var i = 0; i < e.length; i++) out.push(e.charCodeAt(i));
        return out;
    }

    return function (text) {
        var bytes = utf8(text), ver = 0;
        for (var v = 1; v <= 6; v++) {
            var cap = SPEC[v][0] - SPEC[v][1] * SPEC[v][2];
            if (4 + 8 + bytes.length * 8 <= cap * 8) { ver = v; break; }
        }
        if (!ver) return null;
        var spec = SPEC[ver], dataLen = spec[0] - spec[1] * spec[2];
        // bit stream: mode 0100, 8-bit count, data, terminator, pad
        var bits = [];
        var put = function (val, n) { for (var i = n - 1; i >= 0; i--) bits.push((val >>> i) & 1); };
        put(4, 4); put(bytes.length, 8);
        bytes.forEach(function (b) { put(b, 8); });
        put(0, Math.min(4, dataLen * 8 - bits.length));
        while (bits.length % 8) bits.push(0);
        var data = [];
        for (var i = 0; i < bits.length; i += 8) {
            var b = 0;
            for (var j = 0; j < 8; j++) b = (b << 1) | bits[i + j];
            data.push(b);
        }
        for (var p = 0; data.length < dataLen; p++) data.push(p % 2 ? 0x11 : 0xEC);
        // blocks (all the same size for these versions), interleaved
        var nb = spec[2], bl = dataLen / nb, div = rsDivisor(spec[1]), blocks = [], ecs = [];
        for (i = 0; i < nb; i++) {
            var blk = data.slice(i * bl, (i + 1) * bl);
            blocks.push(blk);
            ecs.push(rsRemainder(blk, div));
        }
        var code = [];
        for (i = 0; i < bl; i++) for (j = 0; j < nb; j++) code.push(blocks[j][i]);
        for (i = 0; i < spec[1]; i++) for (j = 0; j < nb; j++) code.push(ecs[j][i]);

        var size = ver * 4 + 17, m = [], fn = [];
        for (i = 0; i < size; i++) { m.push([]); fn.push([]); for (j = 0; j < size; j++) { m[i].push(false); fn[i].push(false); } }
        var set = function (x, y, dark) { m[y][x] = dark; fn[y][x] = true; };
        // timing
        for (i = 0; i < size; i++) { set(6, i, i % 2 === 0); set(i, 6, i % 2 === 0); }
        // finders + separators
        var finder = function (cx, cy) {
            for (var dy = -4; dy <= 4; dy++) for (var dx = -4; dx <= 4; dx++) {
                var x = cx + dx, y = cy + dy, d = Math.max(Math.abs(dx), Math.abs(dy));
                if (x >= 0 && x < size && y >= 0 && y < size) set(x, y, d !== 2 && d !== 4);
            }
        };
        finder(3, 3); finder(size - 4, 3); finder(3, size - 4);
        // alignment
        var al = ALIGN[ver];
        for (i = 0; i < al.length; i++) for (j = 0; j < al.length; j++) {
            if ((i === 0 && j === 0) || (i === 0 && j === al.length - 1) || (i === al.length - 1 && j === 0)) continue;
            for (var ay = -2; ay <= 2; ay++) for (var ax = -2; ax <= 2; ax++) set(al[i] + ax, al[j] + ay, Math.max(Math.abs(ax), Math.abs(ay)) !== 1);
        }
        // format info (M = 0, mask 0)
        var fd = (0 << 3) | 0, rem = fd;
        for (i = 0; i < 10; i++) rem = (rem << 1) ^ ((rem >>> 9) * 0x537);
        var fb = ((fd << 10) | rem) ^ 0x5412;
        var bit = function (k) { return ((fb >>> k) & 1) !== 0; };
        for (i = 0; i <= 5; i++) set(8, i, bit(i));
        set(8, 7, bit(6)); set(8, 8, bit(7)); set(7, 8, bit(8));
        for (i = 9; i < 15; i++) set(14 - i, 8, bit(i));
        for (i = 0; i < 8; i++) set(size - 1 - i, 8, bit(i));
        for (i = 8; i < 15; i++) set(8, size - 15 + i, bit(i));
        set(8, size - 8, true);
        // data, zigzag, mask 0 ((x + y) % 2 == 0)
        var k = 0;
        for (var right = size - 1; right >= 1; right -= 2) {
            if (right === 6) right = 5;
            for (var vert = 0; vert < size; vert++) {
                for (j = 0; j < 2; j++) {
                    var x = right - j, up = ((right + 1) & 2) === 0, y = up ? size - 1 - vert : vert;
                    if (fn[y][x]) continue;
                    var dark = false;
                    if (k < code.length * 8) dark = ((code[k >>> 3] >>> (7 - (k & 7))) & 1) !== 0;
                    k++;
                    if ((x + y) % 2 === 0) dark = !dark;
                    m[y][x] = dark;
                }
            }
        }
        return m;
    };
})();

// Draw it into a canvas element: white quiet zone, black modules.
function qrDraw(canvas, text) {
    var m = qrMatrix(text);
    if (!m) return false;
    var n = m.length + 8, px = Math.floor(canvas.width / n), off = Math.floor((canvas.width - px * n) / 2);
    var g = canvas.getContext("2d");
    g.fillStyle = "#fff";
    g.fillRect(0, 0, canvas.width, canvas.height);
    g.fillStyle = "#000";
    for (var y = 0; y < m.length; y++) for (var x = 0; x < m.length; x++) if (m[y][x]) g.fillRect(off + (x + 4) * px, off + (y + 4) * px, px, px);
    return true;
}
