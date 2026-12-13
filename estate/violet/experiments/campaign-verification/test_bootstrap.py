import hashlib
import unittest
import bootstrap
import cost_bootstrap

SEEDS = ('11', '29', '47', '67', '89')

class BootstrapChecks(unittest.TestCase):
    def test_fixed_differences_and_matrix(self):
        roots = [{'id': s, 'stratum': s, 'arms': {
            'candidate': {k: [1] for k in SEEDS},
            'control': {k: [0] for k in SEEDS}}} for s in ('matched', 'shift')]
        result = bootstrap.replay({'lane':'X-16','roots':roots,'contrasts':[['candidate','control']]})
        self.assertEqual(result['matrix_sha256'], hashlib.sha256(bytes(80000)).hexdigest())
        contrast = result['contrasts'][0]
        self.assertEqual((contrast['point'],contrast['lower_2_5'],contrast['upper_97_5']), (1,1,1))
        self.assertEqual(set(contrast['per_seed'].values()), {1})
        roots[0]['arms']['candidate'].pop('11')
        with self.assertRaises(ValueError):
            bootstrap.replay({'lane':'X-16','roots':roots,'contrasts':[['candidate','control']]})

    def test_capped_cost_and_negative_case(self):
        good = {'pass1':1,'success':1,'capped_calls':2,'capped_seconds':1}
        bad = {'pass1':0,'success':0,'capped_calls':8,'capped_seconds':5}
        roots = [{'id':s,'stratum':s,'arms':{
            'candidate':{k:[good] for k in SEEDS}, 'control':{k:[bad] for k in SEEDS}}} for s in ('matched','shift')]
        result = cost_bootstrap.replay({'lane':'X-16','roots':roots,'contrasts':[['candidate','control']]})
        self.assertEqual(result['matrix_sha256'], hashlib.sha256(bytes(80000)).hexdigest())
        metrics = result['contrasts'][0]['metrics']
        self.assertEqual(metrics['pass1']['lower_2_5'], 1)
        self.assertEqual(metrics['capped_calls']['point'], .75)
        self.assertEqual(metrics['capped_seconds']['point'], .8)
        roots[0]['arms']['control']['11'] = [dict(bad, capped_calls=7)]
        with self.assertRaises(ValueError):
            cost_bootstrap.replay({'lane':'X-16','roots':roots,'contrasts':[['candidate','control']]})

if __name__ == '__main__':
    unittest.main()
