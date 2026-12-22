import { fixture } from '../src/index.js';

if (fixture() !== 'polyorch') {
  throw new Error('fixture mismatch');
}
