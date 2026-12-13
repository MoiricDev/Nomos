import unittest
from historical_exclusions import shape

class HistoricalShapeChecks(unittest.TestCase):
    def test_instantiated_and_projected_example(self):
        case={'choices':[['+','-'],['x','7']], 'ast':{'node':'binary','op':{'slot':0},
            'left':{'node':'value_slot','slot':1},'right':{'node':'literal','value':42}}}
        self.assertEqual(shape(case,'00',False),'(sum|literal|var)')
        self.assertEqual(shape(case,'00',True),'(hole:+,-|hole:literal,var|literal)')
    def test_branch_family_and_sort(self):
        x={'node':'x'};c={'node':'literal','value':2}
        case={'choices':[], 'ast':{'node':'branch','test':{'op':{'fixed':'>'},'left':x,'right':c},'then':x,'else':c}}
        self.assertEqual(shape(case,'',False),'(if|order|literal|var|literal|var)')

if __name__=='__main__':unittest.main()
