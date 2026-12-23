/// <reference types="astro/client" />

interface Window {
  Terminal?: any;
}

declare module '*.json' {
  const value: any;
  export default value;
}
