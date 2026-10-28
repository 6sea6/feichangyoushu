"""Isolated export options; original trees, editable equations and figure rules survive."""
import copy
import tempfile
import unittest
from pathlib import Path
from docx import Document
from backend.exports import Node, TreeParser, _group_options, _option_columns, export_questions
from backend.word_export import _option_text_width


def options(content):
    return ''.join(f'<p class="option"><span class="option-label">{label}.</span>{content}</p>' for label in 'ABCD')


FORMULA='<math><mfrac><mrow>'+''.join('<mi>'+c+'</mi><mo>+</mo>' for c in 'abcdefghijk')+'<mi>l</mi></mrow><mrow><mi>x</mi><mo>+</mo><mi>y</mi></mrow></mfrac></math>'
LONG_TEXT='已知各项条件满足题中要求，判断变换后所得等式是否始终成立并保留全部数学条件。'


class ExportOptionsTests(unittest.TestCase):
    def test_adjacent_semantic_options_preserve_formula_and_are_idempotent(self):
        tree=TreeParser('<p>题干</p>'+options(FORMULA)).root
        grouped=_group_options(tree)
        self.assertEqual(grouped.children[1].attrs['class'],'options auto-options')
        self.assertEqual([c.text()[:2] for c in grouped.children[1].children],['A.','B.','C.','D.'])
        self.assertEqual(grouped.children[1].children[0].children[1].tag,'math')
        expected=copy.deepcopy(grouped)
        self.assertEqual(_group_options(grouped),expected)
        graphics=TreeParser('<div class="options cols2"><div>A.<img src="a.png"></div><div>B.<img src="b.png"></div></div>').root.children[0]
        self.assertEqual(_option_columns(graphics.children,500,_option_text_width,classes={'cols2'}),2)
        interrupted=TreeParser(options('短').replace('B.</span>','B.</span>').replace('<p class="option"><span class="option-label">C.', '<p>题干间隔</p><p class="option"><span class="option-label">C.')).root
        self.assertFalse(any(isinstance(c,Node) and 'options' in c.attrs.get('class','') for c in _group_options(interrupted).children))

    def test_measured_columns_and_editable_word_rows(self):
        questions=[]
        for content,expected in [('<math><mi>x</mi></math>',4),(FORMULA,2),(LONG_TEXT,1)]:
            markup='<p>选择题</p>'+options(content)
            choices=_group_options(TreeParser(markup).root).children[1].children
            self.assertEqual(_option_columns(choices,175*72/25.4,_option_text_width),expected)
            questions.append({'question_type':'选择题','stem_html':markup})
        baseline=copy.deepcopy(questions)
        with tempfile.TemporaryDirectory() as directory:
            root=Path(directory)
            export_questions(questions,'docx',False,root/'choices.docx',root)
            document=Document(root/'choices.docx')
            rows=[p for p in document.paragraphs if any(label+'.' in p.text for label in 'ABCD')]
            self.assertEqual([p.text.count('\t') for p in rows],[3,1,1,0,0,0,0])
            self.assertEqual(len(document._element.xpath('.//m:f')),4)
            self.assertEqual(len(document._element.xpath('.//m:oMath')),8)
            # Choice text and option paragraphs may flow across page boundaries.
            self.assertTrue(all(p.paragraph_format.keep_together is False for p in rows))
            self.assertTrue(all(p.paragraph_format.keep_with_next is False for p in rows))
            export_questions(questions,'pdf',False,root/'choices.pdf',root)
            export_questions(questions,'html',False,root/'choices.html',root)
            self.assertIn('auto-options', (root/'choices.html').read_text(encoding='utf-8'))
        self.assertEqual(questions,baseline)


if __name__=='__main__':unittest.main()
