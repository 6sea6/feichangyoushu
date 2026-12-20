"""Build an offline inspection page with embedded vector and raster assets."""

import argparse
import base64
import json
import os
from pathlib import Path
from urllib.parse import quote

from gemini_client import read_json


def asset(path, html, mime=None):
    if not path.is_file():
        return None
    try:
        url = quote(Path(os.path.relpath(path, html.parent)).as_posix())
    except ValueError:
        url = path.resolve().as_uri()
    data = {"url": url}
    if mime:
        data["src"] = f"data:{mime};base64," + base64.b64encode(path.read_bytes()).decode("ascii")
    return data


def build_html(summary, work, html, whitelist=None):
    items = []
    for state in summary["items"]:
        qid = state["qid"]
        rounds = []
        for record in state["rounds"]:
            number = record["round"]
            folder = work / f"Q{qid}" / f"round{number}"
            rounds.append({
                **record,
                "compare": asset(folder / "compare.png", html, "image/png"),
                "svg": asset(folder / "figure.svg", html, "image/svg+xml") if record.get("local", {}).get("svg_ok") else None,
                "tex": asset(folder / "figure.tex", html),
                "judge_json": asset(folder / "judge_result.json", html),
            })
        items.append({
            "qid": qid, "desc": state["desc"], "best": state["best_round"],
            "catalog_reused": state.get("catalog_reused"),
            "source_bytes": state.get("source_bytes"),
            "source": asset(Path(state["spec"]["png_path"]), html, "image/png"),
            "final_svg": asset(work / f"final/Q{qid}.svg", html,
                               "image/svg+xml" if state.get("catalog_reused") else None)
                         if state["complete"] and state["best_round"] else None,
            "final_tex": asset(work / f"final/Q{qid}.tex", html) if state["complete"] and state["best_round"] else None,
            "rounds": rounds,
        })
    counts = None
    if whitelist:
        entries = read_json(whitelist)
        counts = [len(entries), sum(row["decision"] == "whitelist_math_svg" for row in entries),
                  sum(row["decision"] == "exclude_object_or_icon" for row in entries)]
    data = json.dumps({"items": items, "whitelist": counts, "status": summary["status"],
                       "error": summary.get("error")}, ensure_ascii=False).replace("<", "\\u003c")
    html.parent.mkdir(parents=True, exist_ok=True)
    temp = html.with_suffix(".html.tmp")
    temp.write_text(PAGE.replace("/* EMBEDDED_DATA */", data), encoding="utf-8")
    temp.replace(html)


PAGE = """<!doctype html>
<html lang="zh-CN"><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>数学题图矢量复绘验收</title>
<style>
:root{font:15px system-ui,"Microsoft YaHei",sans-serif;color:#172637;background:#edf2f6}
*{box-sizing:border-box}body{margin:0}header,main{padding:24px max(24px,calc((100vw - 1380px)/2))}
header{background:#122a41;color:#fff}h1{margin:0 0 10px;font-size:30px}h2,h3{margin:0 0 12px}
#stats{color:#c9e0ec}section,article{background:#fff;border:1px solid #cbd8e2;border-radius:10px;padding:16px;margin-bottom:16px}
.toolbar,.links{display:flex;flex-wrap:wrap;align-items:center;gap:8px;margin:10px 0}
button,select{font:inherit;color:inherit;background:#f6f9fb;border:1px solid #a9bdce;border-radius:6px;padding:5px 10px;cursor:pointer}
button[aria-pressed=true]{background:#123f60;color:white}a{color:#185785}label{display:flex;gap:6px;align-items:center}
.pair{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:10px}.pane{min-width:0}
.viewport{height:clamp(195px,30vw,340px);overflow:hidden;background:#fff;border:1px solid #bfcbd6;border-radius:6px;cursor:grab;touch-action:none;overscroll-behavior:contain}
.viewport:active{cursor:grabbing}.viewport img{max-width:none;min-width:0;display:block;user-select:none;pointer-events:none}
.pixel{image-rendering:pixelated}.label{font-size:13px;color:#435b70;margin:0 0 5px}
.missing{padding:16px;color:#7b4b24}.compare{display:block;width:100%;border:1px solid #cbd8e2;border-radius:6px}
.review{display:grid;gap:10px;grid-template-columns:minmax(0,2fr) minmax(230px,1fr);margin-top:10px}
pre{white-space:pre-wrap;overflow-wrap:anywhere;font:13px/1.45 ui-monospace,monospace;background:#eef3f7;border-radius:6px;padding:12px;margin:6px 0}
.verdict{font-weight:650;color:#174f6a}#status{color:#964722}summary{cursor:pointer}
@media(max-width:740px){header,main{padding:15px}.review{grid-template-columns:minmax(0,1fr)}h1{font-size:24px}}
</style>
<header><h1>数学题图矢量复绘验收</h1><div id="stats"></div></header>
<main>
<p id="status" hidden></p>
<section id="inspection"><h2>逐轮精审</h2>
<div id="questions" class="toolbar" role="group" aria-label="题号"></div>
<div id="rounds" class="toolbar" role="group" aria-label="轮次"></div>
<div id="focus"></div></section>
<h2>最终候选</h2><div id="cards"></div>
</main>
<script id="data" type="application/json">/* EMBEDDED_DATA */</script>
<script>
const dataset = JSON.parse(document.getElementById('data').textContent);
const byId = id => document.getElementById(id);
function node(tag, text, cls) {
  const element = document.createElement(tag);
  if (text != null) element.textContent = text;
  if (cls) element.className = cls;
  return element;
}
function link(parent, file, label) {
  if (!file) return;
  const a = node('a', label);
  a.href = file.url;
  a.target = '_blank';
  a.rel = 'noopener';
  parent.append(a);
}
function comparison(source, vector) {
  const widget = node('div');
  const toolbar = node('div', null, 'toolbar');
  const pair = node('div', null, 'pair');
  const panes = [
    ['原始 PNG', source], ['矢量 SVG', vector]
  ].map(([label, file]) => {
    const pane = node('div', null, 'pane');
    const view = node('div', null, 'viewport');
    const img = file ? node('img') : null;
    if (img) {
      img.src = file.src;
      img.alt = label;
      view.append(img);
    } else view.append(node('div', '没有通过本机校验的 SVG', 'missing'));
    pane.append(node('div', label, 'label'), view);
    pair.append(pane);
    return {view, img};
  });
  let zoom = 100, panX = 0, panY = 0;
  const clamp = (v, min, max) => Math.max(min, Math.min(max, v));
  const extent = p => [p.view.scrollWidth - p.view.clientWidth, p.view.scrollHeight - p.view.clientHeight];
  function place() {
    for (const pane of panes) {
      const [x, y] = extent(pane);
      pane.view.scrollLeft = x * panX;
      pane.view.scrollTop = y * panY;
    }
  }
  const buttons = [];
  for (const level of [50, 100, 200, 400, 800]) {
    const button = node('button', level + '%');
    button.onclick = () => scale(level);
    toolbar.append(button);
    buttons.push([level, button]);
  }
  const slider = node('input');
  slider.type = 'range';
  slider.min = '25';
  slider.max = '800';
  const zoomLabel = node('label', '缩放');
  const value = node('output');
  const pixel = node('input');
  pixel.type = 'checkbox';
  pixel.onchange = () => panes[0].img?.classList.toggle('pixel', pixel.checked);
  const pixelLabel = node('label', 'PNG 像素颗粒');
  pixelLabel.prepend(pixel);
  slider.oninput = () => scale(Number(slider.value));
  zoomLabel.append(slider, value);
  toolbar.append(zoomLabel, pixelLabel);
  function layout() {
    const fittedHeight = Math.max(195, ...panes.map(({view, img}) =>
      img?.naturalWidth ? Math.ceil(view.clientWidth * img.naturalHeight / img.naturalWidth) + 2 : 0));
    for (const {view} of panes) view.style.height = fittedHeight + 'px';
    for (const pane of panes) if (pane.img) pane.img.style.width = pane.view.clientWidth * zoom / 100 + 'px';
    place();
  }
  function scale(next, anchor = panes[0], x = .5, y = .5) {
    next = clamp(Math.round(next), 25, 800);
    const box = anchor.view;
    const before = [(box.scrollLeft + box.clientWidth * x) / Math.max(1, anchor.img?.offsetWidth || box.clientWidth),
      (box.scrollTop + box.clientHeight * y) / Math.max(1, anchor.img?.offsetHeight || box.clientHeight)];
    zoom = next;
    slider.value = String(zoom);
    value.textContent = zoom + '%';
    for (const [level, button] of buttons) button.setAttribute('aria-pressed', String(level === zoom));
    layout();
    const [dx, dy] = extent(anchor);
    panX = dx ? clamp((before[0] * anchor.img.offsetWidth - box.clientWidth * x) / dx, 0, 1) : 0;
    panY = dy ? clamp((before[1] * anchor.img.offsetHeight - box.clientHeight * y) / dy, 0, 1) : 0;
    place();
  }
  for (const pane of panes) {
    if (!pane.img) continue;
    pane.img.addEventListener('load', layout);
    const view = pane.view;
    view.addEventListener('wheel', event => {
      event.preventDefault();
      const box = view.getBoundingClientRect();
      scale(zoom * (event.deltaY < 0 ? 1.17 : 1 / 1.17), pane,
        (event.clientX - box.left) / box.width, (event.clientY - box.top) / box.height);
    }, {passive:false});
    let drag;
    view.onpointerdown = event => {
      if (event.button !== 0) return;
      drag = [event.clientX, event.clientY, view.scrollLeft, view.scrollTop];
      view.setPointerCapture(event.pointerId);
    };
    view.onpointermove = event => {
      if (!drag) return;
      const [dx, dy] = extent(pane);
      if (dx) panX = clamp((drag[2] + drag[0] - event.clientX) / dx, 0, 1);
      if (dy) panY = clamp((drag[3] + drag[1] - event.clientY) / dy, 0, 1);
      place();
    };
    view.onlostpointercapture = () => { drag = null; };
  }
  widget.append(toolbar, pair);
  requestAnimationFrame(() => scale(100));
  const observer = new ResizeObserver(() => {
    if (!widget.isConnected) observer.disconnect();
    else layout();
  });
  observer.observe(pair);
  return widget;
}
function verdict(round) {
  if (round?.judge) return round.judge.verdict + ' · ' + round.judge.score_100 + '/100';
  if (!round) return '等待运行';
  return round.local?.svg_ok ? '待取得有效评判' : '本轮无可用 SVG';
}
const totals = dataset.whitelist;
byId('stats').textContent = [
  totals ? 'PNG 总数 ' + totals[0] + '　数学白名单 ' + totals[1] + '　保留 PNG ' + totals[2] : null,
  '本次题图 ' + dataset.items.length
].filter(Boolean).join('　｜　');
if (dataset.status !== 'complete') {
  const status = byId('status');
  status.hidden = false;
  status.textContent = '运行状态 ' + dataset.status + (dataset.error ? ' · ' + dataset.error : '');
}
const questionButtons = [];
for (const item of dataset.items) {
  const select = node('button', 'Q' + item.qid);
  select.onclick = () => selected(item);
  byId('questions').append(select);
  questionButtons.push([item, select]);
  const card = node('article');
  const best = item.rounds.find(round => round.round === item.best);
  const svgB = best?.local?.final_svg_bytes;
  const srcB = item.source_bytes;
  const sizeText = (srcB && svgB)
    ? ` · ${(srcB/1024).toFixed(1)} KiB → ${(svgB/1024).toFixed(1)} KiB (-${((1 - svgB/srcB)*100).toFixed(1)}%)`
    : '';
  const catalogReuse = item.catalog_reused;
  const verdictLine = catalogReuse
    ? '目录精确复用 · ' + (catalogReuse.approval_source || 'catalog')
    : (best ? 'Round ' + best.round + ' · ' : '') + verdict(best) + sizeText;
  card.append(node('h3', 'Q' + item.qid + (item.desc ? ' · ' + item.desc : '')),
    node('p', verdictLine, 'verdict'),
    comparison(item.source, best?.svg || (catalogReuse ? item.final_svg : null)));
  const links = node('div', null, 'links');
  link(links, item.source, '原 PNG');
  link(links, item.final_svg, '最终 SVG');
  link(links, item.final_tex, '最终 TeX');
  for (const round of item.rounds) link(links, round.compare, 'Round ' + round.round + ' 对照图');
  card.append(links);
  byId('cards').append(card);
}
function focus(item, chosen) {
  const bar = byId('rounds'), display = byId('focus');
  bar.replaceChildren();
  display.replaceChildren();
  for (const round of item.rounds) {
    const button = node('button', 'Round ' + round.round);
    button.setAttribute('aria-pressed', String(round === chosen));
    button.onclick = () => focus(item, round);
    bar.append(button);
  }
  display.append(node('p', verdict(chosen), 'verdict'), comparison(item.source, chosen?.svg));
  if (!chosen) return;
  const details = node('div', null, 'review');
  const picture = node('div');
  if (chosen.compare) {
    const image = node('img', null, 'compare');
    image.src = chosen.compare.src;
    image.alt = 'Round ' + chosen.round + ' 原图与 Edge 渲染并排对照';
    picture.append(image);
  }
  const links = node('div', null, 'links');
  link(links, chosen.compare, '对照图');
  link(links, chosen.svg, '本轮 SVG');
  link(links, chosen.tex, '本轮 TeX');
  link(links, chosen.judge_json, '评判 JSON');
  picture.append(links);
  const evidence = node('div');
  if (chosen.judge) {
    const review = chosen.judge;
    evidence.append(node('p', review.summary_zh));
    for (const [title, key] of [['原图自检与纠偏','source_corrections'], ['硬伤','fatal_errors'], ['视觉差异','visual_diffs'], ['返修指令','fix_instructions']]) {
      if (!review[key]?.length) continue;
      const list = node('ul');
      for (const text of review[key]) list.append(node('li', text));
      evidence.append(node('strong', title), list);
    }
    const disclosure = node('details');
    disclosure.append(node('summary','Gemini 原始评判字段'), node('pre', JSON.stringify(review,null,2)));
    evidence.append(disclosure);
  } else evidence.append(node('pre', chosen.local?.failure || chosen.judge_error || '本轮评判尚未完成'));
  details.append(picture, evidence);
  display.append(details);
}
function selected(item) {
  for (const [entry, button] of questionButtons) button.setAttribute('aria-pressed', String(entry === item));
  focus(item, item.rounds.find(round => round.round === item.best) || item.rounds[0]);
}
if (dataset.items.length) selected(dataset.items[0]);
</script></html>
"""


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("summary", type=Path)
    parser.add_argument("html", type=Path)
    parser.add_argument("--whitelist-json", type=Path)
    args = parser.parse_args()
    build_html(read_json(args.summary), args.summary.resolve().parent, args.html.resolve(), args.whitelist_json)
