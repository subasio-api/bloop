import { test } from '@playwright/test';
import { cspTests } from './csp.ts';

test.beforeEach(({ browserName }) => {
  test.skip(browserName === 'webkit', 'Playwright WebKit on Windows has no WebRTC');
});

cspTests();
