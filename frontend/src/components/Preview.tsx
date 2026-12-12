import { normalizeAnswerTypography } from "../answerTypography.js";
import { autoPreviewCss, iframePreviewCss } from "../previewStyles";
import {
  mountPreview,
  observePreviewLayout,
  prepareContinuousQuestion,
  preparePreview,
  previewMarkup,
  type PreparedPreview,
  type PreviewQuestion,
} from "../continuousPreview";
import { memo, useLayoutEffect, useMemo, useRef } from "react";
import type { Question } from "../shared/types";
import { cx } from "../shared/ui";

let autoPreviewSheet: CSSStyleSheet | null | undefined;

function getAutoPreviewSheet(): CSSStyleSheet | null {
  if (autoPreviewSheet !== undefined) return autoPreviewSheet;
  try {
    const sheet = new CSSStyleSheet();
    sheet.replaceSync(autoPreviewCss);
    autoPreviewSheet = sheet;
  } catch {
    autoPreviewSheet = null;
  }
  return autoPreviewSheet;
}

function ShadowAutoPreview({
  html,
  title,
  answer = false,
  flushTop = false,
  flushBottom = false,
}: {
  html: PreparedPreview;
  title: string;
  answer?: boolean;
  flushTop?: boolean;
  flushBottom?: boolean;
}) {
  const hostRef = useRef<HTMLDivElement>(null);
  const bodyRef = useRef<HTMLDivElement | null>(null);
  const lastHtmlRef = useRef<PreparedPreview | null>(null);
  useLayoutEffect(() => {
    const host = hostRef.current;
    if (!host) return;
    let shadow = host.shadowRoot;
    if (!shadow) {
      shadow = host.attachShadow({ mode: "open" });
      const sheet = getAutoPreviewSheet();
      if (sheet && "adoptedStyleSheets" in shadow) {
        try {
          shadow.adoptedStyleSheets = [sheet];
        } catch {
          const style = document.createElement("style");
          style.textContent = autoPreviewCss;
          shadow.append(style);
        }
      } else {
        const style = document.createElement("style");
        style.textContent = autoPreviewCss;
        shadow.append(style);
      }
      const body = document.createElement("div");
      shadow.append(body);
      bodyRef.current = body;
      lastHtmlRef.current = null;
    } else if (!bodyRef.current) {
      bodyRef.current = shadow.querySelector<HTMLDivElement>(".preview-body");
      if (!bodyRef.current) {
        const body = document.createElement("div");
        shadow.append(body);
        bodyRef.current = body;
      }
    }
    const body = bodyRef.current!;
    body.className = cx("preview-body", answer && "answer-body", flushTop && "flush-top", flushBottom && "flush-bottom");
    if (lastHtmlRef.current !== html || body.dataset.answer !== String(answer)) {
      mountPreview(body, html);
      if (answer) normalizeAnswerTypography(body);
      body.dataset.answer = String(answer);
      lastHtmlRef.current = html;
    }
    return observePreviewLayout(host, shadow);
  }, [html, answer, flushTop, flushBottom]);
  return (
    <div className="preview-container">
      <div
        ref={hostRef}
        className="preview preview-shadow-host"
        role="region"
        aria-label={title}
        style={{ containerType: "inline-size", minHeight: flushBottom ? 0 : 80 }}
      />
    </div>
  );
}

export function Preview({
  html,
  question,
  assetPreviewId,
  height = 140,
  title = "题目预览",
  autoHeight = false,
  answer = false,
  flushTop = false,
  flushBottom = false,
}: {
  html?: string;
  question?: PreviewQuestion;
  assetPreviewId?: string;
  height?: number;
  title?: string;
  autoHeight?: boolean;
  answer?: boolean;
  flushTop?: boolean;
  flushBottom?: boolean;
}) {
  const displayedHtml = useMemo(
    () =>
      question
        ? prepareContinuousQuestion(question, assetPreviewId)
        : preparePreview(html, assetPreviewId),
    [question, html, assetPreviewId],
  );
  if (autoHeight || answer) {
    return (
      <ShadowAutoPreview
        answer={answer}
        html={displayedHtml}
        title={title}
        flushTop={flushTop}
        flushBottom={flushBottom}
      />
    );
  }
  const base = location.origin + "/";
  const bodyClass = cx(flushTop && "flush-top", flushBottom && "flush-bottom");
  const doc = `<!doctype html><html><head><meta charset="utf-8"><base href="${base}"><style>${iframePreviewCss}</style></head><body class="${bodyClass}">${previewMarkup(displayedHtml)}</body></html>`;
  return (
    <div className="preview-container">
      <iframe
        className="preview"
        sandbox=""
        referrerPolicy="no-referrer"
        title={title}
        srcDoc={doc}
        style={{ height }}
      />
    </div>
  );
}

export const BasketQuestionPreview = memo(function BasketQuestionPreview({
  question,
  flushTop = false,
  flushBottom = false,
  mistake = false,
}: {
  question: Question;
  flushTop?: boolean;
  flushBottom?: boolean;
  mistake?: boolean;
}) {
  return (
    <div className={mistake ? "mistake-preview" : "basket-question-preview"}>
      <Preview
        question={question}
        autoHeight
        flushTop={flushTop}
        flushBottom={flushBottom}
        title={`${mistake ? "错题" : "题"}${question.id}完整题干`}
      />
    </div>
  );
});
