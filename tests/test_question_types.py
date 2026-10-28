import unittest
from backend.question_types import question_type, QUESTION_TYPES, preview_question


class QuestionTypeTests(unittest.TestCase):
    def test_preview_uses_shared_type_without_persisting_inference(self):
        q={'question_type':'解答题','notes':'【题型：填空题】','preview_question_type':'过时值'}
        self.assertEqual(preview_question(q)['preview_question_type'],'填空题')
        self.assertEqual(q['preview_question_type'],'过时值')

    def test_old_model_record_does_not_override_corrected_explicit_type(self):
        notes='【网页模型分类】\n【题型：填空题】\n分类置信度：中'
        self.assertEqual(question_type({'notes':notes}),'填空题')
        self.assertEqual(question_type({'notes':notes,'question_type':'解答题'}),'解答题')
        self.assertEqual(question_type({'notes':notes+'\n教师修订\n【题型：综合题】','question_type':'解答题'}),'综合题')

    def test_priority_and_unknown(self):
        self.assertEqual(question_type({'question_type':'填空题','notes':'【题型：选择题】','title':'解答题'}), '选择题')
        self.assertEqual(question_type({'question_type':'填空题','title':'解答题'}), '填空题')
        self.assertEqual(question_type({'notes':'教师记录\n【题型：选择题】','title':'综合题'}), '选择题')
        self.assertEqual(question_type({'title':'第3题（解答题）'}), '解答题')
        self.assertEqual(question_type({'title':'选择题与填空题综合练习'}), '待判断')
        self.assertEqual(question_type({'title':'练习3','group':'选择题','knowledge':['填空题'],'stem_html':'A. 1 B. 2'}), '待判断')

    def test_notes_types_preserve_source(self):
        for kind in QUESTION_TYPES:
            q={'notes':f'【题型：{kind}】','group':'原始课件组','knowledge':['方程']}
            before=q.copy()
            self.assertEqual(question_type(q),kind)
            self.assertEqual(q,before)


if __name__ == '__main__':
    unittest.main()
