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
.continuous-question.continuous-multiple-figures{grid-template-columns:minmax(0,1fr)}
.continuous-multiple-figures>.continuous-figures{display:flex;flex-wrap:wrap;align-items:flex-end;justify-content:center;gap:12px 20px;width:100%;max-width:100%;justify-self:stretch}
.continuous-multiple-figures>.continuous-figures>.figure-group{flex:0 1 auto;width:fit-content!important;min-width:0;margin:0!important;text-align:center}
.continuous-multiple-figures>.continuous-figures>.figure-group :is(.figure-caption,figcaption){display:block;inline-size:0;min-inline-size:100%;overflow-wrap:anywhere}
.continuous-question .continuous-figures img,.continuous-question .continuous-figures svg{max-width:100%!important;max-height:none!important;width:var(--preview-figure-width,265px)!important;height:auto!important;object-fit:contain}
.continuous-options{display:grid;grid-template-columns:repeat(4,minmax(0,1fr));gap:14px;margin:14px 0}
.continuous-text-options{display:grid;grid-template-columns:minmax(0,1fr);gap:10px 16px;margin:10px 0;align-items:baseline}
.continuous-text-options>p.option{margin:0;min-width:0}
.continuous-text-options .option-label{margin-right:6px}
.continuous-question .continuous-options .option-figure{display:flex!important;flex-direction:column;align-items:center;justify-content:flex-end;gap:6px;margin:0!important;min-width:0}
.continuous-question .continuous-options .option-figure img,.continuous-question .continuous-options .option-figure svg{max-width:100%!important;max-height:none!important;width:var(--preview-figure-width,225px)!important;height:auto!important;object-fit:contain}
@media(max-width:700px){.continuous-options{grid-template-columns:repeat(2,minmax(0,1fr))}}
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
.options{grid-template-columns:repeat(4,minmax(0,1fr))!important}
.options.cols2{grid-template-columns:repeat(2,minmax(0,1fr))!important}
.options.cols1{grid-template-columns:1fr!important}
@container(max-width:700px){
  .options,.options.cols4{grid-template-columns:repeat(2,minmax(0,1fr))!important}
  .figure-group{float:none;margin:8px 0;max-width:100%!important}
  .figure-group img,.figure-group svg{max-width:min(320px,100%)!important}
}
@container(max-width:420px){.options,.options.cols4,.options.cols2{grid-template-columns:1fr!important}}
${commonPreviewCss}
.preview-body{box-sizing:border-box}
.preview-body::after{content:"";display:block;clear:both}
`;

export const iframePreviewCss = `
html{color-scheme:light}
.slide-head{display:flex;align-items:baseline;gap:16px;margin-bottom:12px}
.slide-title{font-size:17px;font-weight:600}
.lesson-label{font-size:12px;color:#7a8b81}
${commonPreviewCss}
`;
