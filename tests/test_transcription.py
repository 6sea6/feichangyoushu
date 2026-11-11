import unittest,xml.etree.ElementTree as ET
import tempfile
from pathlib import Path
from backend.transcription import transcribe_svg
from backend.transcription import render_row,render_mixed

def char(text,x,y,size=35):return dict(text=text,x=x,y=y,size=size)
class TranscriptionTests(unittest.TestCase):
    def test_terminal_point_names_are_not_options_but_spaced_columns_are(self):
        cases=[
            ([('若',0),('A',35),('B',57),('.',79)],0,'若AB.'),
            ([('∠',0),('B',35),('.',57)],0,'∠B.'),
            ([('A',0),('.',22),('1',40),('B',180),('.',202),('2',225)],2,'A.1B.2'),
        ]
        for filename in ['source.svg','renamed.svg']:
            for glyphs,options,expected in cases:
                svg='<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 300 70">'+''.join(f'<use data-text="{t}" transform="matrix(35,0,0,-35,{x},40)"/>' for t,x in glyphs)+'</svg>'
                with tempfile.TemporaryDirectory() as directory:
                    source=Path(directory)/filename;source.write_text(svg,encoding='utf-8')
                    body,_=transcribe_svg(source,{})
                self.assertEqual(body.count('class="option"'),options,body)
                self.assertEqual(''.join(ET.fromstring('<root>'+body+'</root>').itertext()),expected)

    def test_full_size_fraction_is_not_an_overbar(self):
        svg='<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 110">'
        for value,y in [('x',20),('y',65)]:svg+=f'<use data-text="{value}" transform="matrix(35,0,0,-35,10,{y})"/>'
        svg+='<path d="M0 35H40" stroke="black" stroke-width="1"/></svg>'
        with tempfile.TemporaryDirectory() as directory:
            p=Path(directory)/'fraction.svg';p.write_text(svg,encoding='utf-8');body,evidence=transcribe_svg(p,{})
        self.assertEqual(evidence['fraction_count'],1);self.assertIn('<mfrac>',body);self.assertNotIn('<mover',body)

    def test_overbar_does_not_consume_previous_prose_line(self):
        svg='<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 130">'
        for value,x,y in [('与',20,32),('a',10,92),('b',30,92)]:
            svg+=f'<use data-text="{value}" transform="matrix(35,0,0,-35,{x},{y})"/>'
        svg+='<path d="M9 59H49V61H9Z" fill="black"/></svg>'
        with tempfile.TemporaryDirectory() as directory:
            p=Path(directory)/'bar.svg';p.write_text(svg,encoding='utf-8');body,evidence=transcribe_svg(p,{})
        self.assertIn('<mover accent="true">',body)
        self.assertNotIn('<mfrac>',body);self.assertIn('与',body)

    def test_decimal_points_stay_inside_fraction(self):
        svg='<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 120">'
        svg+='<use data-text="求" transform="matrix(35,0,0,-35,150,45)"/>'
        for y in (20,60):
            for value,x in [('0',10),('.',22),('2',28),('x',42)]:
                svg+=f'<use data-text="{value}" transform="matrix(25,0,0,-25,{x},{y})"/>'
        svg+='<path d="M0 35H80" stroke="black" stroke-width="1"/></svg>'
        with tempfile.TemporaryDirectory() as directory:
            p=Path(directory)/'decimal.svg';p.write_text(svg,encoding='utf-8')
            body,evidence=transcribe_svg(p,{})
        self.assertEqual(evidence['fraction_count'],1)
        fraction=next(n for n in ET.fromstring('<root>'+body+'</root>').iter() if n.tag.endswith('mfrac'))
        self.assertEqual(''.join(fraction.itertext()).count('.'),2)
        self.assertNotIn('<msub>',body);self.assertNotIn('<msup>',body)

    def test_source_label_without_dot_uses_number_and_task_context(self):
        from backend.transcription import strip_question_label
        label='<math><mrow><mn>13</mn></mrow></math>'
        self.assertEqual(strip_question_label('<p>'+label+'已知x。</p>',13),'<p>已知x。</p>')
        self.assertEqual(strip_question_label('<p>'+label+'若x。</p>',12),'<p>'+label+'若x。</p>')
        quantity='<p><math><mn>3</mn></math>个三角形。</p>'
        self.assertEqual(strip_question_label(quantity,3),quantity)
        formula='<p><math><mn>3</mn><mi>x</mi></math>的值。</p>'
        self.assertEqual(strip_question_label(formula,3),formula)

    def test_simulated_bold_overprint_is_one_character(self):
        svg='<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 150 60">'
        for char,x in [('教',0),('材',35),('x',70),('x',90)]:
            for extra in ('',' fill="none" stroke="#000"'):
                svg+=f'<use data-text="{char}" transform="matrix(35,0,0,-35,{x},40)"{extra}/>'
        svg+='</svg>'
        with tempfile.TemporaryDirectory() as directory:
            path=Path(directory)/'bold.svg';path.write_text(svg,encoding='utf-8')
            body,evidence=transcribe_svg(path,{})
        self.assertIn('教材',body);self.assertNotIn('教教',body)
        self.assertEqual(evidence['overprint_glyphs_removed'],4)
        self.assertEqual(evidence['glyph_count'],4)
        self.assertEqual(body.count('<mi>x</mi>'),2)

    def test_unicode_power_has_script_geometry(self):
        svg='<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 100 60"><use data-text="x" transform="matrix(35 0 0 35 0 40)"/><use data-text="²" transform="matrix(35 0 0 35 18 40)"/></svg>'
        with tempfile.TemporaryDirectory() as directory:
            path=Path(directory)/'power.svg';path.write_text(svg,encoding='utf8')
            body,evidence=transcribe_svg(path,{})
        self.assertIn('<msup><mi>x</mi><mn>2</mn></msup>',body)
        self.assertFalse(evidence['warnings'])

    def test_negative_exponent_is_one_script(self):
        row=ET.fromstring(render_row([char('x',0,33),char('n',18,21,23),char('-',30,15,18),char('1',42,21,23)]))
        power=row.find('msup');self.assertEqual(len(row.findall('.//msup')),1);self.assertEqual(''.join(power[1].itertext()),'n-1')
    def test_parenthesized_base(self):
        row=ET.fromstring(render_row([char('(',0,33),char('a',15,33),char('-',30,33),char('b',45,33),char(')',60,33),char('2',70,21,23)]))
        self.assertEqual(''.join(row.find('msup')[0].itertext()),'(a-b)')
    def test_prose_and_option_labels_are_outside_math(self):
        output=render_mixed(render_row([char('若',0,33),char('x',35,33),char('为',65,33)]))
        self.assertTrue(output.startswith('若<math'));self.assertTrue(output.endswith('为'))
        self.assertIn('<span class="option-label">A.</span>',render_mixed(render_row([char('A',0,33),char('.',22,33),char('x',40,33)])))
if __name__=='__main__':unittest.main()
