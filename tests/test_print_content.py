"""Export guards: immutable inputs, exact assets and explicit whitespace mode."""
import copy
import hashlib
import tempfile
import unittest
import zipfile
from pathlib import Path
from unittest.mock import patch
from backend.print_content import prepare_print_questions
from backend.exports import export_questions


class PrintContentTests(unittest.TestCase):
    def test_repeated_continuation_prefix_stops_at_new_condition(self):
        from backend.print_content import _join_print_pages
        pages=[{'html':'<p>背景。</p><p>设x大于0。</p><p>（1）求x。</p>'},
               {'html':'<p>背景。</p><p>设x大于0。</p><p>（2）求y。</p><p>设x大于0。</p>'}]
        markup=_join_print_pages(pages)[0]['html']
        self.assertEqual(markup.count('背景。'),1)
        self.assertEqual(markup.count('设x大于0。'),2)
        self.assertIn('（1）求x。',markup);self.assertIn('（2）求y。',markup)

    def test_checked_asset_is_editable_without_changing_question_or_asset(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            raw = b'<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"/>'
            digest = hashlib.sha256(raw).hexdigest()
            asset = root / (digest + '.svg'); asset.write_bytes(raw)
            q = {'id': 71, 'revision': 5, 'answer_reviewed': True, 'notes': '【题型：选择题】',
                 'answer_space': 3, 'pages': [{'id': 'p1', 'html': f'<img src="/assets/{digest}.svg" class="source-panel">'}]}
            baseline = copy.deepcopy(q)
            with patch('backend.print_content.catalog', return_value={digest: {'html': '<p>求<math><mfrac><mrow><mi>x</mi><mo>+</mo><mn>1</mn></mrow><mrow><mi>x</mi><mo>−</mo><mn>1</mn></mrow></mfrac></math>。</p>'}}):
                out, report = prepare_print_questions([q], root)
                self.assertIn('<mfrac>', out[0]['pages'][0]['html'])
                self.assertNotIn('<img', out[0]['stem_html'])
                self.assertEqual(out[0]['answer_space'], 0)
                self.assertEqual(report['editable_body_question_ids'], [71])
                self.assertEqual(report['image_body_question_ids'], [])
                export_questions([q], 'docx', False, root/'sample.docx', root)
            with zipfile.ZipFile(root/'sample.docx') as z:
                document = z.read('word/document.xml').decode()
                self.assertIn('<m:f>', document)
                self.assertNotIn('<w:drawing>', document)
            self.assertEqual(q, baseline)
            self.assertEqual(asset.read_bytes(), raw)

    def test_unknown_image_remains_and_tampered_checked_asset_is_rejected(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory); digest = 'a'*64
            q = {'id': 72, 'pages': [{'html': f'<img class="source-panel" src="/assets/{digest}.svg">'}]}
            with patch('backend.print_content.catalog', return_value={}):
                out, report = prepare_print_questions([q], root)
                self.assertIn('<img', out[0]['stem_html'])
                self.assertEqual(report['image_body_question_ids'], [72])
            (root/(digest+'.svg')).write_bytes(b'changed')
            with patch('backend.print_content.catalog', return_value={digest: {'html': '<p>Replacement</p>'}}):
                with self.assertRaisesRegex(ValueError, '校验失败'):
                    prepare_print_questions([q], root)

    def test_space_mode_and_uncertain_transcription_do_not_duplicate_questions(self):
        q = {'notes': '【题型：填空题】', 'answer_space': 4,
             'stem_html': '<div class="editable-transcription"><p>uncertain</p></div><div class="unresolved-source-graphic"><img class="source-panel" src="/assets/original.png"></div>'}
        auto, _ = prepare_print_questions([q], Path('.'), {'space_mode':'auto'})
        manual, _ = prepare_print_questions([q], Path('.'), {'space_mode': 'manual'})
        self.assertEqual(auto[0]['answer_space'], 0)
        self.assertEqual(manual[0]['answer_space'], 0)
        self.assertNotIn('uncertain', auto[0]['stem_html'])
        self.assertIn('original.png', auto[0]['stem_html'])

    def test_short_types_have_no_lines_solutions_keep_three_and_explicit_zero(self):
        for kind in ('选择题','填空题','解答题','综合题'):
            q={'question_type':kind,'stem_html':'<p>整题。</p>'}
            out,_=prepare_print_questions([q],Path('.'))
            self.assertEqual(out[0]['answer_space'],0 if kind in ('选择题','填空题') else 3)
            q['answer_space']=0
            out,_=prepare_print_questions([q],Path('.'))
            self.assertEqual(out[0]['answer_space'],0)

    def test_unresolved_image_preserves_budget_with_manual_overrides(self):
        q={'question_type':'解答题','stem_html':'<p>如图，求证。</p><img src="f.png">'}
        out,_=prepare_print_questions([q],Path('.'))
        self.assertEqual(out[0]['answer_space'],3)
        q['answer_space']=6
        out,_=prepare_print_questions([q],Path('.'))
        self.assertEqual(out[0]['answer_space'],6)
        out,_=prepare_print_questions([q],Path('.'),{'space_mode':'auto','answer_space':3})
        self.assertEqual(out[0]['answer_space'],3)
        out,_=prepare_print_questions([q],Path('.'),{'space_mode':'manual','answer_space':3})
        self.assertEqual(out[0]['answer_space'],6)
        q.pop('answer_space')
        out,_=prepare_print_questions([q],Path('.'),{'space_mode':'manual','answer_space':5})
        self.assertEqual(out[0]['answer_space'],5)
        q['stem_html']='<p>无题图，只有正文。</p>'
        out,_=prepare_print_questions([q],Path('.'),{'space_mode':'auto','answer_space':3})
        self.assertEqual(out[0]['answer_space'],3)

    def test_single_diagram_height_counts_toward_three_lines(self):
        from PIL import Image
        with tempfile.TemporaryDirectory() as folder:
            root=Path(folder)
            for height,remaining in ((55,2),(110,1),(165,0),(330,0)):
                Image.new('RGB',(110,height),'white').save(root/'f.png')
                q={'question_type':'解答题','stem_html':'<p>作图。</p><img data-print-width-mm="11" src="f.png">'}
                out,_=prepare_print_questions([q],root)
                self.assertEqual(out[0]['answer_space'],remaining)
                q['answer_space']=4
                out,_=prepare_print_questions([q],root,{'space_mode':'manual'})
                self.assertEqual(out[0]['answer_space'],4)
            Image.new('RGB',(50,50),'black').save(root/'g.png')
            q.pop('answer_space')
            q['stem_html']+='<img src="g.png">'
            out,_=prepare_print_questions([q],root)
            # The standard solution square is now 40mm. Its excess over the
            # prose, divided by two pictures, consumes the full three-line budget.
            from backend.answer_space import answer_space_measurement
            self.assertEqual(out[0]['answer_space'],answer_space_measurement(out[0]['pages'],root)['lines'])
            self.assertEqual(out[0]['answer_space'],0)

    def test_short_right_layout_no_longer_binds_text_to_image(self):
        q={'question_type':'填空题','stem_html':'<div class="print-layout-right"><div class="print-text"><p>条件。</p></div><div class="figure-group"><img src="f.png"></div></div>'}
        out,_=prepare_print_questions([q],Path('.'))
        self.assertNotIn('print-layout-right',out[0]['stem_html'])
        self.assertIn('条件。',out[0]['stem_html'])
        self.assertIn('f.png',out[0]['stem_html'])

    def test_pdf_tall_fractions_do_not_cover_adjacent_text(self):
        import pymupdf
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            fraction = '<math><mfrac><mrow><mi>x</mi><mo>+</mo><mn>1</mn></mrow><mrow><mi>x</mi><mo>−</mo><mn>2</mn></mrow></mfrac></math>'
            q = {'stem_html': '<p>FIRST HEADER</p><p>' + fraction + '</p><p>SECOND HEADER</p><p>' + fraction + '</p>'}
            export_questions([q], 'pdf', False, root/'fractions.pdf', root)
            with pymupdf.open(root/'fractions.pdf') as document:
                self.assertEqual(len(document), 1)
                page = document[0]
                # Native MathML remains vector/selectable text rather than images.
                self.assertFalse(page.get_images())
                first = page.search_for('FIRST HEADER')[0]
                second = page.search_for('SECOND HEADER')[0]
                formulas = page.search_for('𝑥')
                self.assertEqual(len(formulas), 4)
                self.assertTrue(all(first.y1 < rect.y0 < second.y0 for rect in formulas[:2]))
                self.assertTrue(all(second.y1 < rect.y0 for rect in formulas[2:]))


if __name__ == '__main__':
    unittest.main()
