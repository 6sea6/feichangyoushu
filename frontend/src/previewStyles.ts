// Fixed to 85% of the 200px simple short-question reference, across complexity tiers.
export const fourOptionLongEdgePx = 170;

const figureOptionCss = `
.continuous-options,.options.continuous-options{display:grid;grid-template-columns:repeat(4,minmax(0,1fr));align-items:stretch;gap:6px 14px;margin:14px 0}
.continuous-options>.option-figure{display:grid!important;grid-row:span 2;grid-template-rows:subgrid;place-items:center;row-gap:inherit;float:none!important;position:static!important;width:auto!important;min-width:0;padding:0!important;margin:0!important}
.continuous-options>.option-figure>:is(.figure-caption,figcaption,p){grid-row:2;align-self:start;text-align:center;margin:0}
.four-figure-options>.option-figure :is(img,svg){display:block;width:var(--preview-figure-width,var(--preview-option-width,auto))!important;max-width:min(100%,${fourOptionLongEdgePx}px)!important;max-height:${fourOptionLongEdgePx}px!important;height:auto!important;object-fit:contain}
@media(max-width:700px){.continuous-options,.options.continuous-options{grid-template-columns:repeat(2,minmax(0,1fr))}}
`;

const commonPreviewCss = `
:is(body,.preview-body){font:15px/1.85 "Microsoft YaHei",sans-serif;margin:0;padding:12px;color:#263c35;overflow-wrap:anywhere}
:is(body,.preview-body).flush-top{padding-top:0}
:is(body,.preview-body).flush-bottom{padding-bottom:0}
img{max-width:100%;height:auto}
table{border-collapse:collapse;max-width:100%}
td,th{padding:6px;border:1px solid #d8e2dc}
p{margin:0 0 9px}
svg{max-width:100%;height:auto}
a{color:#176b54}
.fraction{display:inline-flex;vertical-align:middle;flex-direction:column;line-height:1.1;text-align:center}
.fraction>span:first-child{border-bottom:1.5px solid;padding-bottom:3px}
.fraction>span:last-child{padding-top:3px}
.blank{display:inline-block;min-width:3em;border-bottom:1.5px solid #222;height:1em;vertical-align:baseline}
.options,.subitems{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:12px 16px;margin:10px 0;padding:0;list-style:none;align-items:baseline}
.options.cols4,.graphic-label-row{grid-template-columns:repeat(4,minmax(0,1fr))}
.options.cols1,.subitems.cols1{grid-template-columns:1fr}
.math-item{display:flex;align-items:baseline;gap:8px;min-width:0}
.item-label{flex:0 0 auto}
.math-body{min-width:0}
.figure-group{display:inline-block;max-width:100%;vertical-align:top;padding:6px}
.figure-caption{text-align:center;font-size:13px}
.subq{margin-left:18px}
i,em,math{font-family:'Times New Roman',serif}
.qtext{position:static;max-width:100%;width:auto;font-size:inherit}
mtable[columnalign="left"]>mtr>mtd,mtd[columnalign="left"]{text-align:-webkit-left;text-align:left}
mtable[columnalign="right"]>mtr>mtd,mtd[columnalign="right"]{text-align:-webkit-right;text-align:right}
`;

export const continuousPreviewCss = `
.continuous-question{display:grid;grid-template-columns:minmax(0,1fr) auto;gap:18px;align-items:start}
.continuous-figures{width:max-content;max-width:var(--preview-rail-limit,340px);min-width:0;justify-self:end}
.continuous-question:not(:has(.continuous-figures)){grid-template-columns:minmax(0,1fr)}
.continuous-text,.continuous-section,.continuous-question .qtext,.continuous-question .source-page,.continuous-question .fixed-source-question{height:auto!important;min-height:0!important;max-height:none!important;padding:0!important;position:static!important;inset:auto!important;transform:none!important;overflow:visible!important;max-width:100%!important;width:auto!important}
.continuous-question .figure-group{float:none!important;display:block!important;padding:0!important;margin:0 0 12px!important;max-width:100%!important}
.continuous-question .figure-group>img,.continuous-question .figure-group>svg{display:block}
.continuous-figures>.figure-group:last-child{margin-bottom:0!important}
.continuous-figures>.figure-group{min-width:0!important}
.continuous-figures>.figure-group :is(.figure-caption,figcaption){display:block;inline-size:0;min-inline-size:100%;overflow-wrap:anywhere}
.continuous-question.continuous-multiple-figures{grid-template-columns:minmax(0,1fr)}
.continuous-multiple-figures>.continuous-figures{display:flex;flex-wrap:wrap;align-items:flex-end;justify-content:center;gap:12px 20px;width:100%;max-width:100%;justify-self:stretch}
.continuous-multiple-figures>.continuous-figures>.figure-group{flex:0 1 auto;width:fit-content!important;min-width:0;margin:0!important;text-align:center}
.continuous-question .continuous-figures img,.continuous-question .continuous-figures svg{max-width:100%!important;max-height:none!important;width:var(--preview-figure-width,265px)!important;height:auto!important;object-fit:contain}
${figureOptionCss}
.continuous-text-options{display:grid;grid-template-columns:minmax(0,1fr);gap:10px 16px;margin:10px 0;align-items:baseline}
.continuous-text-options>p.option{margin:0;min-width:0}
.continuous-text-options .option-label{margin-right:6px}
.continuous-options:not(.four-figure-options)>.option-figure :is(img,svg){max-width:100%!important;max-height:none!important;width:var(--preview-figure-width,225px)!important;height:auto!important;object-fit:contain}
.continuous-question .source-panel{clear:both}.continuous-section:empty{display:none}
@media(max-width:600px){.continuous-question{grid-template-columns:minmax(0,1fr)}.continuous-figures{max-width:100%;justify-self:end}}
`;

export const autoPreviewCss = `
:host{display:block;width:100%;container-type:inline-size;color-scheme:light;overflow:hidden}
${continuousPreviewCss.replace(/@media\(/g, '@container(')}
.slide-head{display:none!important}
.source-page{display:flow-root}
.figure-group{float:right;max-width:340px!important;margin:0 0 12px 20px}
.figure-group img,.figure-group svg{max-width:320px!important;max-height:240px!important;width:auto!important;height:auto!important;object-fit:contain}
.source-panel{clear:both;max-width:100%}
.source-panel .figure-group{float:none;max-width:100%!important;margin:0}
.source-panel img,.source-panel .figure-group img,.source-panel .figure-group svg{max-width:100%!important;max-height:none!important;height:auto!important}
.options:not(.continuous-options){grid-template-columns:repeat(4,minmax(0,1fr))!important}
.options.cols2:not(.continuous-options){grid-template-columns:repeat(2,minmax(0,1fr))!important}
.options.cols1:not(.continuous-options){grid-template-columns:1fr!important}
@container(max-width:700px){
  .options:not(.continuous-options),.options.cols4:not(.continuous-options){grid-template-columns:repeat(2,minmax(0,1fr))!important}
  .figure-group{float:none;margin:8px 0;max-width:100%!important}
  .figure-group img,.figure-group svg{max-width:min(320px,100%)!important}
}
@container(max-width:420px){.options:is(.cols2,.cols4):not(.continuous-options),.options:not(.continuous-options){grid-template-columns:1fr!important}}
${commonPreviewCss}
.preview-body{box-sizing:border-box}
.answer-body{max-height:min(68vh,48rem);overflow:auto;overscroll-behavior:contain;font:16px/1.65 "Times New Roman","SimSun","Songti SC",serif;color:#202020}
.answer-body :is(math,mi,mn,mo,mtext){font-family:"Times New Roman",SimSun,serif;font-style:normal}
.answer-body mi:is([data-math-role="variable"],[data-math-role="identifier"]){font-style:italic}
.answer-body mo[stretchy="true"]{font-family:"STIX Two Math","Cambria Math",math}
.answer-body :is(.parallel-symbol,.congruent-symbol){font-family:SimSun,"Noto Serif SC",serif;font-style:normal}
.answer-body .circled-number{font-family:"STIX Two Math",serif;font-style:normal;line-height:1}
.answer-body :is(svg,img){height:auto;max-width:100%;object-fit:contain}
.answer-body .answer-key{font-weight:bold;padding:.25em .6em;margin-bottom:.6em;border-inline-start:3px solid currentColor}
.answer-body .answer-key p{margin:0}
.answer-body .answer-solution p{margin:0 0 .3em}
.answer-body .calc-step:not([style*="margin-inline-start"]){padding-inline-start:2em}
.answer-body .score-point{font-size:.85em;color:#535353;margin-inline-start:.8em}
.answer-body math[display="block"]{display:block math;width:fit-content;max-width:100%;margin:.35em 0;text-align:left}
.answer-body mtable{math-style:normal}
.preview-body:has(>.continuous-question){padding-inline:0}
.preview-body::after{content:"";display:block;clear:both}
`;

export const iframePreviewCss = `
html{color-scheme:light}
.slide-head{display:flex;align-items:baseline;gap:16px;margin-bottom:12px}
.slide-title{font-size:17px;font-weight:600}
.lesson-label{font-size:12px;color:#7a8b81}
${commonPreviewCss}
${figureOptionCss}
`;
