import { createApp } from 'vue';
import { createPinia } from 'pinia';
import App from './App.vue';
import './styles/theme.css';
import './styles/workbench.css';
import './styles/hig-theme.css';

document.addEventListener('contextmenu', (event) => {
  event.preventDefault();
});

createApp(App).use(createPinia()).mount('#app');
