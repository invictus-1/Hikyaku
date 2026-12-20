// Run with @resvg/resvg-js installed and Segoe UI + Yu Mincho available.
// Output must be a new folder. The committed PNGs work without these tools.
const fs = require("node:fs");
const { Resvg } = require("@resvg/resvg-js");
const out = process.argv[2];
if (!out) throw Error("Choose an output folder");
fs.mkdirSync(out);
const scene = fs
  .readFileSync("assets/scene.svg", "utf8")
  .replace(/^[^>]*>/, "")
  .replace("</svg>", "");
for (const social of [false, true]) {
  const height = social ? 640 : 320;
  const type = social
    ? '<text x="75" y="209" font-family="Yu Mincho" font-size="114" fill="#85e5cb">飛脚</text><text x="75" y="332" font-weight="600" font-size="104" letter-spacing="-3">Hikyaku</text><text x="81" y="442" font-size="39">Copy files in parallel.</text><text x="81" y="497" font-size="39" fill="#85e5cb">Verify every copy.</text>'
    : '<text x="64" y="172" font-size="91" font-weight="600" letter-spacing="-3">Hikyaku</text><text x="444" y="168" font-size="57" font-family="Yu Mincho" fill="#85e5cb">飛脚</text><text x="68" y="236" font-size="31" fill="#c8dce2">Verified file transfers for Windows</text>';
  const art = social ? "translate(-925 69) scale(3.25)" : "translate(-240 0) scale(2.14)";
  const svg =
    '<svg xmlns="http://www.w3.org/2000/svg" width="1280" height="' +
    height +
    '" viewBox="0 0 1280 ' +
    height +
    '"><rect width="1280" height="640" fill="#101720"/><g transform="' +
    art +
    '">' +
    scene +
    '</g><defs><linearGradient id="veil"><stop stop-color="#101720"/><stop offset=".35" stop-color="#101720" stop-opacity=".99"/><stop offset=".73" stop-color="#101720" stop-opacity="0"/></linearGradient><linearGradient id="shade" x2="0" y2="1"><stop offset=".112" stop-color="#101720"/><stop offset=".28" stop-color="#101720" stop-opacity="0"/><stop offset=".7" stop-color="#101720" stop-opacity="0"/><stop offset=".865" stop-color="#101720"/></linearGradient></defs><rect width="1280" height="640" fill="url(#veil)"/>' +
    (social ? '<rect width="1280" height="640" fill="url(#shade)"/>' : "") +
    '<g font-family="Segoe UI" fill="#f8fafc">' +
    type +
    "</g></svg>";
  const file = out + (social ? "/social" : "/banner");
  fs.writeFileSync(file + ".png", new Resvg(svg).render().asPng(), { flag: "wx" });
}
