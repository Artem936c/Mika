import { describe, expect, it } from 'vitest';
import { address, localService, needsProvider } from './providerSetup';

describe('provider setup', () => {
  it('compares the effective address and preserves the service path', () => {
    expect(address('openai', '')).toBe(address('openai', ' https://api.openai.com/v1/ '));
    expect(address('openai', 'https://example.test/First/')).not.toBe(address('openai', 'https://example.test/first/'));
  });

  it('does not ask for a cloud key for an OpenAI-compatible loopback server', () => {
    for (const url of ['http://localhost:8080/v1', 'http://127.0.0.1:1234/v1', 'http://[::1]:1234']) {
      expect(needsProvider({kind:'openai',base_url:url,model:'model',has_key:false})).toBe(false);
    }
    expect(localService('openai','http://localhost.other.test')).toBe(false);
    expect(localService('openai','http://127.0.0.1@other.test')).toBe(false);
    expect(localService('openai','data:text/plain,localhost')).toBe(false);
    expect(needsProvider({kind:'openai',base_url:'',model:'model',has_key:false})).toBe(true);
    expect(needsProvider({kind:'ollama',base_url:'',model:'  ',has_key:false})).toBe(true);
  });
});
