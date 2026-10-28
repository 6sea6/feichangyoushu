"""Browser geometry tests for the public preview, without a production database."""
import base64,copy,io,json,shutil,subprocess,unittest
from pathlib import Path
from PIL import Image,ImageDraw
from playwright.sync_api import sync_playwright

ROOT=Path(__file__).resolve().parents[1]


class PreviewFigureSizingTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        node=shutil.which('node') or str(Path.home()/'.cache/codex-runtimes/codex-primary-runtime/dependencies/node/bin/node.exe')
        source=subprocess.run([node,'-e',"const fs=require('fs'),ts=require('./frontend/node_modules/typescript');process.stdout.write(ts.transpile(fs.readFileSync('frontend/src/continuousPreview.ts','utf8'),{module:ts.ModuleKind.ESNext,target:ts.ScriptTarget.ES2022}));"],cwd=ROOT,capture_output=True,text=True,encoding='utf-8',check=True).stdout
        cls.playwright=sync_playwright().start()
        cls.browser=cls.playwright.chromium.launch(channel='msedge',headless=True)
        cls.page=cls.browser.new_page(viewport={'width':1200,'height':900})
        cls.page.evaluate('(()=>{'+source.replace('export ','')+';window.preview={continuousQuestionHtml,continuousPreviewCss,fitPreviewFigures};})()')
        out=io.BytesIO();im=Image.new('RGB',(600,400),'white');ImageDraw.Draw(im).line([(10,390),(300,10),(590,390),(10,390)],fill='black',width=3);im.save(out,format='PNG')
        cls.src='data:image/png;base64,'+base64.b64encode(out.getvalue()).decode()

    @classmethod
    def tearDownClass(cls):
        cls.browser.close();cls.playwright.stop()

    def fixture(self,kind='解答题',level='standard',role='diagram',identity='a'):
        fid='figure-'+identity;pid='page-'+identity
        return {'id':identity,'source_key':'source-'+identity,'question_type':kind,
                'pages':[{'id':pid,'html':f'<p>已知三角形的对应条件，求证。</p><div class="figure-group"><img src="{self.src}"></div>'}],
                'course_layout':[{'id':pid,'figures':[{'id':fid,'src':self.src}]}],
                'print_layout':{'figures':[{'id':fid,'complexity':level,'role':role}]}}

    def render(self,q,width=1000):
        rendered=self.page.evaluate('q=>{const before=JSON.stringify(q);const html=preview.continuousQuestionHtml(q);return {html,unchanged:JSON.stringify(q)===before}}',q)
        self.assertTrue(rendered['unchanged'])
        html=rendered['html']
        self.page.evaluate('({html,width})=>{document.querySelector("iframe")?.remove();const f=document.createElement("iframe");f.style.width=width+"px";f.style.height="800px";f.srcdoc="<style>body{margin:0}img{max-width:100%;height:auto}"+preview.continuousPreviewCss+"</style>"+html;document.body.append(f)}',{'html':html,'width':width})
        f=self.page.locator('iframe').element_handle().content_frame()
        f.wait_for_function('document.querySelector(".continuous-question") && Array.from(document.images).every(i=>i.complete)')
        self.page.evaluate('()=>preview.fitPreviewFigures(document.querySelector("iframe").contentDocument)')
        return f

    def size(self,frame):
        return frame.locator('.figure-group img,.figure-group > svg').first.evaluate('(i)=>({w:i.getBoundingClientRect().width,h:i.getBoundingClientRect().height,level:i.dataset.previewComplexity})')

    def test_levels_types_and_identity_independence(self):
        for kind,widths in [('选择题',(200,225,250)),('填空题',(200,225,250)),('解答题',(240,265,290)),('综合题',(240,265,290))]:
            for level,width in zip(('simple','standard','complex'),widths):
                with self.subTest(kind=kind,level=level):
                    q=self.fixture(kind,level)
                    a=self.size(self.render(q))
                    self.assertAlmostEqual(a['w'],width,delta=.1)
                    self.assertAlmostEqual(a['h']/a['w'],2/3,delta=.005)
                    b=self.size(self.render(self.fixture(kind,level,identity='different-source-987')))
                    self.assertEqual(a,b)

    def test_missing_and_ambiguous_hints_are_conservative(self):
        q=self.fixture();q['print_layout']=None
        self.assertEqual(self.size(self.render(q))['w'],265)
        q=self.fixture(role='grid');del q['print_layout']['figures'][0]['complexity']
        self.assertEqual(self.size(self.render(q))['w'],290)
        q=self.fixture(level='simple');q['course_layout'][0]['figures'].append({'id':'second','src':self.src})
        q['print_layout']['figures'].append({'id':'second','complexity':'complex'})
        self.assertEqual(self.size(self.render(q))['w'],265)
        q['pages'][0]['html']=q['pages'][0]['html'].replace('<img ','<img data-figure-id="second" ')
        self.assertEqual(self.size(self.render(q))['w'],290)

    def mixed_options(self,identity='mixed'):
        q=self.fixture('选择题',identity=identity)
        page=q['pages'][0];page['html']='<p>请选择正确图形。</p>';figures=[];hints=[]
        for index,(level,size) in enumerate(zip(('standard','complex','simple','standard'),((600,400),(400,600),(1600,800),(800,1600)))):
            w,h=size
            svg=f'<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}"><rect x="1" y="1" width="{w-2}" height="{h-2}" fill="white" stroke="black"/></svg>'
            src='data:image/svg+xml;base64,'+base64.b64encode(svg.encode()).decode()
            fid=f'{identity}-figure-{index}'
            page['html']+=f'<div class="figure-group option-figure"><img data-figure-id="{fid}" src="{src}"><span class="figure-caption">{chr(65+index)}</span></div>'
            figures.append({'id':fid,'src':src});hints.append({'id':fid,'complexity':level,'role':'option'})
        q['course_layout'][0]['figures']=figures;q['print_layout']['figures']=hints
        return q

    def all_sizes(self,frame):
        return frame.locator('[data-preview-reference-px]').evaluate_all('(imgs)=>imgs.map(i=>({w:i.getBoundingClientRect().width,h:i.getBoundingClientRect().height,level:i.dataset.previewComplexity}))')

    def test_mixed_option_levels_use_smallest_tier_and_preserve_aspect_ratios(self):
        q=self.mixed_options()
        # Option membership takes precedence over a diagram's composite role.
        q['print_layout']['figures'][0]['role']='composite'
        before=copy.deepcopy(q)
        frame=self.render(q);sizes=self.all_sizes(frame)
        self.assertEqual(q,before)
        self.assertEqual([i['level'] for i in sizes],['standard','complex','simple','standard'])
        for size,ratio in zip(sizes,(2/3,3/2,1/2,2)):
            self.assertAlmostEqual(max(size['w'],size['h']),200,delta=.1)
            self.assertAlmostEqual(size['h']/size['w'],ratio,delta=.005)
        self.assertEqual(frame.locator('.continuous-options .figure-caption').all_text_contents(),list('ABCD'))
        self.assertEqual(sizes,self.all_sizes(self.render(self.mixed_options('other-source-id'))))

    def test_narrow_columns_shrink_together_and_wider_window_restores_size(self):
        frame=self.render(self.mixed_options(),220)
        small=self.all_sizes(frame);sides=[max(s['w'],s['h']) for s in small]
        self.assertLess(max(sides),200)
        self.assertLess(max(sides)-min(sides),.1)
        self.assertFalse(frame.evaluate('document.documentElement.scrollWidth>innerWidth+1'))
        for width,expected in ((1000,200),(220,None),(1000,200)):
            self.page.locator('iframe').evaluate('(el,w)=>el.style.width=w+"px"',width)
            self.page.evaluate('()=>preview.fitPreviewFigures(document.querySelector("iframe").contentDocument)')
            sides=[max(s['w'],s['h']) for s in self.all_sizes(frame)]
            self.assertLess(max(sides)-min(sides),.1)
            if expected:self.assertAlmostEqual(sides[0],expected,delta=.1)

    def test_shared_tier_spans_continuations_but_not_source_panels_or_other_questions(self):
        q=self.mixed_options();page=q['pages'][0]
        # Keep two figures on each source page; all four must share one tier.
        split=page['html'].index('<div class="figure-group option-figure">',page['html'].index('>B<'))
        tail=page['html'][split:];page['html']=page['html'][:split]
        q['pages'].append({'id':'continuation','html':tail})
        figures=q['course_layout'][0]['figures'];q['course_layout'].append({'id':'continuation','figures':figures[2:]});q['course_layout'][0]['figures']=figures[:2]
        # Full-page source images are outside the tier budget.
        page['html']+='<div class="source-panel"><div class="figure-group"><img src="'+self.src+'"></div></div>'
        frame=self.render(q)
        self.assertEqual(len(self.all_sizes(frame)),4)
        self.assertTrue(all(abs(max(s['w'],s['h'])-200)<.1 for s in self.all_sizes(frame)))
        other=self.fixture('解答题','complex');other_html=self.page.evaluate('q=>preview.continuousQuestionHtml(q)',other)
        frame.evaluate('html=>document.body.insertAdjacentHTML("beforeend",html)',other_html)
        frame.wait_for_function('Array.from(document.images).every(i=>i.complete)')
        self.page.evaluate('()=>preview.fitPreviewFigures(document.querySelector("iframe").contentDocument)')
        second=frame.locator('.continuous-question').nth(1).locator('img').first
        self.assertAlmostEqual(second.evaluate('i=>i.getBoundingClientRect().width'),290,delta=.1)

    def test_composite_short_side_limit_and_narrow_container(self):
        q=self.fixture(role='composite');size=self.size(self.render(q))
        self.assertEqual(size['w'],340)
        self.assertAlmostEqual(size['h'],340*2/3,delta=.1)
        f=self.render(q,220);size=self.size(f)
        self.assertLessEqual(size['w'],220)
        self.assertFalse(f.evaluate('document.documentElement.scrollWidth>innerWidth+1'))

    def test_legacy_inline_panel_metadata_uses_the_same_screen_rules(self):
        q=self.fixture();q.pop('course_layout');q.pop('print_layout')
        q['pages'][0]['html']=q['pages'][0]['html'].replace('<img ', '<img data-print-role="composite" data-print-complexity="standard" data-print-panel-rows="2" data-print-panel-columns="3" ')
        frame=self.render(q)
        image=frame.locator('.figure-group img').first
        self.assertEqual(image.get_attribute('data-preview-panel-rows'),'2')
        self.assertEqual(image.get_attribute('data-preview-panel-columns'),'3')
        size=self.size(frame);self.assertGreater(size['w'],340)
        self.assertAlmostEqual(size['w']/size['h'],1.5,places=3)

    def test_explicit_composite_panels_use_single_panel_reference_and_stacked_limits(self):
        for rows,columns,width,height in [(1,1,265,265*2/3),(1,2,397.5,265),(2,2,530,530*2/3)]:
            with self.subTest(rows=rows,columns=columns):
                q=self.fixture(role='composite')
                q['print_layout']['figures'][0]['panel_grid']={'rows':rows,'columns':columns}
                f=self.render(q,1600);size=self.size(f)
                self.assertAlmostEqual(size['w'],width,delta=.1)
                self.assertAlmostEqual(size['h'],height,delta=.1)
                self.assertEqual(size['level'],'standard')
        q=self.fixture(role='composite');q['print_layout']['figures'][0]['panel_grid']={'rows':1,'columns':2}
        f=self.render(q,220);size=self.size(f)
        self.assertLessEqual(size['w'],220)
        self.assertFalse(f.evaluate('document.documentElement.scrollWidth>innerWidth+1'))
        self.page.locator('iframe').evaluate('(el)=>el.style.width="1600px"')
        self.page.evaluate('()=>preview.fitPreviewFigures(document.querySelector("iframe").contentDocument)')
        self.assertAlmostEqual(self.size(f)['w'],397.5,delta=.1)
        # Composite is a structural role; an ungraded one stays standard.
        del q['print_layout']['figures'][0]['complexity']
        self.assertEqual(self.size(self.render(q,1600))['level'],'standard')
        # The same grid hint inside an answer option does not enlarge that option.
        q=self.mixed_options();q['print_layout']['figures'][0].update(role='composite',panel_grid={'rows':1,'columns':2})
        self.assertTrue(all(abs(max(s['w'],s['h'])-200)<.1 for s in self.all_sizes(self.render(q))))

    def test_option_membership_source_panel_and_inline_vector(self):
        q=self.fixture('选择题');q['pages'][0]['html']=q['pages'][0]['html'].replace('class="figure-group"','class="figure-group option-figure"')
        f=self.render(q,220)
        self.assertEqual(f.locator('.continuous-options .option-figure').count(),1)
        self.assertEqual(f.locator('.continuous-figures').count(),0)
        self.assertLessEqual(self.size(f)['w'],110)
        q['pages'][0]['html']='<div class="source-panel">'+q['pages'][0]['html']+'</div>'
        f=self.render(q)
        self.assertEqual(f.locator('.source-panel [data-preview-reference-px]').count(),0)
        q=self.fixture();q['pages'][0]['html']='<p>坐标图。</p><div class="figure-group" data-print-role="grid"><svg viewBox="0 0 400 800"><path d="M0 0L400 800" stroke="black"/></svg></div>'
        f=self.render(q);size=self.size(f)
        self.assertEqual(size['h'],290);self.assertEqual(size['w'],145)
        self.assertEqual(f.locator('svg path').get_attribute('d'),'M0 0L400 800')

    def test_package_preview_rewrites_association_only_in_copy(self):
        from backend.package_import import _preview_question
        from backend.course_package import compatibility_pages
        q=self.fixture();q['course_layout'][0]['html']='<p>题干</p>'
        q['course_layout'][0]['figures'][0]['src']='/assets/sample.png'
        q['pages']=compatibility_pages(q['course_layout']);q['stem_html']=q['pages'][0]['html']
        original=copy.deepcopy(q)
        rendered=_preview_question(q,{'assets/sample.png':b'fixture'})
        self.assertEqual(q,original)
        self.assertTrue(rendered['course_layout'][0]['figures'][0]['src'].startswith('data:image/png;base64,'))
        self.assertIn(rendered['course_layout'][0]['figures'][0]['src'],rendered['pages'][0]['html'])


if __name__=='__main__':unittest.main()
